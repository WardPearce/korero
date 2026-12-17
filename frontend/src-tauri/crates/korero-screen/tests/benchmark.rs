//! An isolated Linux/X11 comparison workload. Run with scripts/benchmark-screen.sh.
#![cfg(target_os = "linux")]

mod support;

use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use korero_screen::{list_sources, open_source, publish, watch, Codec, Frame, FrameFormat, Options, ShareStatus, SourceKind, WatchSource};
use serde_json::json;
use support::Backend;
use tokio::time::timeout;
use x11rb::{
    connection::Connection,
    protocol::xproto::{ChangeGCAux, ConnectionExt, CreateWindowAux, Rectangle, WindowClass},
};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const CELL: u16 = 20;

struct Measurements {
    rendered: [Option<Instant>; 128],
    decoded: Vec<Instant>,
    transit_ms: Vec<f64>,
    last_marker: Option<u8>,
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs a software GL workload, X11 capture and the real Bun media backend"]
async fn screen_gaming_workload() {
    assert_eq!(std::env::var("KORERO_PRIVATE_BENCHMARK_DISPLAY").as_deref(), Ok("1"));
    korero_screen::initialize_capture();
    let backend = Backend::start().await;
    let (publisher, snapshot) = backend.connect("publisher").await;
    let (viewer, _) = backend.connect("viewer").await;
    let channel = &snapshot.channels[0].id;
    publisher.join(channel).await;
    viewer.join(channel).await;

    let game_fps = Arc::new(Mutex::new(Vec::new()));
    let child = Command::new("stdbuf").args(["-oL", "glxgears", "-fullscreen", "-swapinterval", "0"]).env("vblank_mode", "0")
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("glxgears is required");
    let mut game = Game(child);
    let output = game.0.stdout.take().unwrap();
    let fps = game_fps.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some((_, value)) = line.rsplit_once(" = ") {
                if let Some(value) = value.strip_suffix(" FPS").and_then(|value| value.parse::<f64>().ok()) {
                    fps.lock().unwrap().push(value);
                }
            }
        }
    });
    tokio::time::sleep(Duration::from_millis(800)).await;
    let measured = Arc::new(Mutex::new(Measurements {
        rendered: [None; 128], decoded: Vec::new(), transit_ms: Vec::new(), last_marker: None,
    }));
    let stamp = Marker::new();
    let timing = measured.clone();
    let marker = tokio::spawn(async move {
        let mut timer = tokio::time::interval(Duration::from_millis(90));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        for value in (0_u8..128).cycle() {
            timer.tick().await;
            timing.lock().unwrap().rendered[usize::from(value)] = Some(Instant::now());
            stamp.draw(value);
        }
    });

    let capture = list_sources().await.unwrap().into_iter().find(|source| source.kind == SourceKind::Display).unwrap();
    let capture = open_source(capture, Arc::new(|_| {})).await.unwrap();
    capture.show_preview(false);
    let share = publish(publisher.room(channel), capture, Options {
        height: Some(HEIGHT),
        fps: 60,
        bitrate: 8_000_000,
        codec: Some(Codec::H264),
        ..Options::default()
    }).unwrap();
    let mut status = share.status.clone();
    let live = timeout(Duration::from_secs(30), status.wait_for(|status| !matches!(status, ShareStatus::Connecting))).await.unwrap().unwrap();
    let ShareStatus::Live { producer_id, .. } = &*live else { panic!("Publication failed: {live:?}") };
    let ready = Instant::now();
    let capture_stats = measured.clone();
    let mut receive = watch(viewer.room(channel), vec![WatchSource {
        producer_id: producer_id.clone(),
        audio_producer_id: None,
        volume: 0,
        format: FrameFormat::Bgra,
        frames: Arc::new(move |frame| {
            let Frame::Bgra { width, height, bytes } = frame else { return; };
            if width != WIDTH || height != HEIGHT { return; }
            let now = Instant::now();
            let mut value = 0_u8;
            for bit in 0..7 {
                let x = usize::from(CELL) * bit + usize::from(CELL) / 2;
                let pixel = ((WIDTH as usize) * (usize::from(CELL) / 2) + x) * 4;
                if bytes[pixel] > 128 { value |= 1 << bit; }
            }
            let mut capture_stats = capture_stats.lock().unwrap();
            capture_stats.decoded.push(now);
            if capture_stats.last_marker != Some(value) {
                capture_stats.last_marker = Some(value);
                if let Some(rendered) = capture_stats.rendered[usize::from(value)] {
                    let latency = now.duration_since(rendered).as_secs_f64() * 1000.;
                    if latency < 500. { capture_stats.transit_ms.push(latency); }
                }
            }
        }),
    }]);
    drop(live);

    timeout(Duration::from_secs(15), async {
        loop {
            if !measured.lock().unwrap().decoded.is_empty() { break; }
            assert!(receive.status.borrow().error.is_none() && receive.status.borrow().stream_errors.is_empty(),
                "Receive pipeline failed: {:?}", receive.status.borrow().stream_errors);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await.expect("No decoded benchmark frame");
    let startup_ms = ready.elapsed().as_secs_f64() * 1000.;
    let first = Instant::now();
    let start_ticks = cpu_ticks();
    let starting_game_samples = game_fps.lock().unwrap().len();
    tokio::time::sleep(Duration::from_secs(16)).await;
    let elapsed = first.elapsed().as_secs_f64();
    let cpu = cpu_ticks() - start_ticks;
    let fps = game_fps.lock().unwrap().iter().skip(starting_game_samples).copied().collect::<Vec<_>>();
    let mut data = measured.lock().unwrap();
    data.decoded.retain(|instant| *instant >= first);
    let frame_ms: Vec<_> = data.decoded.windows(2).map(|frames| {
        frames[1].duration_since(frames[0]).as_secs_f64() * 1000.
    }).collect();
    let decoded_fps = data.decoded.len() as f64 / elapsed;
    assert!(!fps.is_empty() && !frame_ms.is_empty() && !data.transit_ms.is_empty(), "Benchmark did not collect frame statistics");
    println!("{}", json!({
        "gameFps": fps.iter().sum::<f64>() / fps.len() as f64,
        "decodedFps": decoded_fps,
        "p95DecodedFrameIntervalMs": percentile(frame_ms, 0.95),
        "firstDecodedFrameMs": startup_ms,
        "p50MarkerLatencyMs": percentile(data.transit_ms.clone(), 0.50),
        "p95MarkerLatencyMs": percentile(data.transit_ms.clone(), 0.95),
        "markerSamples": data.transit_ms.len(),
        "mediaProcessCpuTicksPerSecond": cpu as f64 / elapsed,
        "mediaProcessPeakRssKiB": peak_rss(),
    }));
    drop(data);

    receive.set_sources(Vec::new());
    let _ = timeout(Duration::from_secs(5), receive.status.wait_for(|status| status.transport_id.is_none())).await;
    drop(receive);
    drop(share);
    marker.abort();
    drop(game);
    backend.stop().await;
}

struct Game(Child);

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Marker {
    connection: x11rb::rust_connection::RustConnection,
    window: u32,
    gc: u32,
}

impl Marker {
    fn new() -> Self {
        let (connection, screen) = x11rb::connect(None).unwrap();
        let root = &connection.setup().roots[screen];
        let window = connection.generate_id().unwrap();
        let gc = connection.generate_id().unwrap();
        connection.create_window(x11rb::COPY_DEPTH_FROM_PARENT, window, root.root, 0, 0, CELL * 7, CELL,
            0, WindowClass::INPUT_OUTPUT, root.root_visual, &CreateWindowAux::new().override_redirect(1))
            .unwrap().check().unwrap();
        connection.create_gc(gc, window, &Default::default()).unwrap().check().unwrap();
        connection.map_window(window).unwrap().check().unwrap();
        Self { connection, window, gc }
    }

    fn draw(&self, value: u8) {
        for bit in 0..7 {
            let px = if value & (1 << bit) == 0 { 0 } else { 0x00ff_ffff };
            self.connection.change_gc(self.gc, &ChangeGCAux::new().foreground(px)).unwrap();
            self.connection.poly_fill_rectangle(self.window, self.gc, &[Rectangle {
                x: (bit * CELL) as i16, y: 0, width: CELL, height: CELL,
            }]).unwrap();
        }
        self.connection.flush().unwrap();
    }
}

fn percentile(mut points: Vec<f64>, quantile: f64) -> f64 {
    points.sort_unstable_by(f64::total_cmp);
    points[((points.len() - 1) as f64 * quantile).round() as usize]
}

fn cpu_ticks() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    stat.rsplit_once(") ").unwrap().1.split_whitespace().skip(11).take(2)
        .map(|ticks| ticks.parse::<u64>().unwrap()).sum()
}

fn peak_rss() -> u64 {
    std::fs::read_to_string("/proc/self/status").unwrap().lines().find_map(|line| {
        line.strip_prefix("VmHWM:")?.split_whitespace().next()?.parse().ok()
    }).unwrap()
}
