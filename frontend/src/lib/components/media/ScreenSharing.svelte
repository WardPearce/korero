<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _, locale } from "#lib/i18n";
  import { BitsConfig, Portal } from "bits-ui";
  import { Monitor, MonitorUp, Square, Video, VideoOff, X } from "@lucide/svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import SliderField from "#lib/components/fields/SliderField.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import ScreenShareViewer from "./ScreenShareViewer.svelte";
  import { desktopApp, messageFrom, type ScreenShare, type Snapshot } from "#lib/connection/client";
  import { mobileApp, supportsApplicationAudio, supportsBrowserScreenCapture, supportsScreenSourceAudio } from "#lib/connection/platform";
  import { listApplicationAudio, mixApplicationAudio, type ApplicationAudioMix, type ApplicationAudioSetting, type ApplicationAudioSource } from "#lib/media/application-audio";
  import { ShareAudioOutput } from "#lib/media/share-audio";
  import { chooseScreen, BrowserScreenShareEngine, supportsWebRtc } from "#lib/media/screen-media";
  import { NativeCapture, NativeScreenPlayback, NativeScreenShareEngine, chooseNativeScreen, nativeScreenCapabilities, type ScreenCapabilities } from "#lib/media/native-screen";
  import type { ScreenCapture, ScreenSettings, ScreenShareEngine, ScreenSubscription, ScreenVideo, VideoSource } from "#lib/media/screen-types";
  import { tauriDesktopApp } from "#lib/connection/tauri";
  import {
    defaultCameraCapture, defaultScreenCapture, getCapturePreferences, saveCapturePreferences, type CapturePreferences,
  } from "#lib/preferences";

  let { snapshot, visible, controlsTarget, inlineTarget, source = "screen" }: {
    snapshot: Snapshot; visible: boolean; controlsTarget?: HTMLElement; inlineTarget?: HTMLElement; source?: VideoSource;
  } = $props();
  type AudioMode = "none" | "source" | "applications";
  interface Publication {
    id: string;
    title: string;
    capture: ScreenCapture;
    preview: ScreenVideo;
    settings: ScreenSettings;
    requestedAudio: boolean;
    applicationAudio?: ApplicationAudioMix;
    /** The gain stage viewers hear; absent when the share sends no audio. */
    output?: ShareAudioOutput;
    audioVolume: number;
    audioMuted: boolean;
    session?: ScreenShareEngine;
    readonly channel: string;
    readonly connection: string;
    producerId?: string;
    seen: boolean;
    starting: boolean;
    closing: boolean;
    editing: boolean;
    failure: string;
  }

  let publications = $state<Publication[]>([]);
  let setupOpen = $state(false);
  let setupForm = $state<HTMLFormElement>();
  let choosing = $state(false);
  let publishing = $state(false);
  let draft = $state.raw<ScreenCapture>();
  let picking: AbortController | undefined;
  let nativeCapabilities = $state.raw<ScreenCapabilities>();
  let editing = $state<Publication>();
  let setupVersion = 0;
  let incoming: ScreenShareEngine | undefined;
  let incomingChannel: string | null = null;
  let incomingConnection: string | null = null;
  const watched = new SvelteMap<string, { subscription: ScreenSubscription; stream?: ScreenVideo }>();
  const closing = new SvelteSet<string>();
  let stoppingReceiving = $state(false);
  let switchingCamera = $state(false);
  let error = $state("");
  let setupError = $state("");
  const initialCapture = untrack(() => source === "camera" ? defaultCameraCapture : defaultScreenCapture);
  let captureDefaults = $state.raw<CapturePreferences>(initialCapture);
  let resolution = $state(String(initialCapture.resolution ?? 0));
  let frameRate = $state(String(initialCapture.frameRate));
  let videoKbps = $state<number | undefined>(initialCapture.videoBitrate / 1000);
  let audioMode = $state<AudioMode>("none");
  let canMixApplications = $state(false);
  let audioApplications = $state<ApplicationAudioSetting[]>([]);
  let availableApplications = $state.raw<ApplicationAudioSource[]>([]);
  let loadingApplications = $state(false);
  let applicationError = $state("");
  let audioKbps = $state("128");
  let audioVolume = $state(100);
  let sourceHasAudio = $state(false);
  let requestedAudio = $state(false);
  let cameraDevice = $state("");
  let cameraDevices = $state.raw<{ value: string; label: string }[]>([]);
  let destroyed = false;

  const camera = $derived(source === "camera");
  const native = $derived(!camera && tauriDesktopApp());
  const canShareSourceAudio = $derived(native ? nativeCapabilities?.systemAudio === true : supportsScreenSourceAudio());
  // Browsers only hand over a tab's audio; the desktop app captures the whole system minus Korero.
  const tabAudioOnly = !desktopApp();
  const sourceAudio = $derived(audioMode === "source");
  const applicationAudioEnded = $derived($_("screen.share.applicationAudioEnded"));
  const audioModes: { value: AudioMode; label: string; disabled?: boolean }[] = $derived([
    { value: "none", label: $_("screen.share.noAudio") },
    { value: "source", label: $_("screen.share.sourceAudio"), disabled: !canShareSourceAudio },
    { value: "applications", label: $_("screen.share.applications") },
  ]);
  const CaptureIcon = $derived(camera ? Video : MonitorUp);
  const WatchIcon = $derived(camera ? Video : Monitor);
  const StopIcon = $derived(camera ? VideoOff : Square);
  const title = $derived(camera ? $_("screen.share.camera") : editing ? $_("admin.editNamed", { name: editing.title.toLocaleLowerCase($locale) }) : $_("screen.share.shareScreen"));
  const cameraResolutions = [360, 480, 720, 1080].map((height) => ({ value: String(height), label: `${height}p` }));
  const screenResolutions = $derived([{ value: "0", label: $_("screen.share.sourceResolution") }, ...cameraResolutions, { value: "1440", label: "1440p" }, ...(native ? [{ value: "2160", label: "2160p (4K)" }] : [])]);
  const frameRates = $derived([5, 15, 30, 60].map((fps) => ({ value: String(fps), label: $_("screen.share.fps", { fps }) })));
  const audioBitrates = [64, 96, 128, 192, 256, 320].map((bitrate) => ({ value: String(bitrate), label: String(bitrate) }));
  const canCapture = $derived(camera
    ? typeof navigator !== "undefined" && typeof navigator.mediaDevices?.getUserMedia === "function"
    : native
      ? nativeCapabilities?.capture === true && nativeCapabilities.encode.length > 0
      : supportsBrowserScreenCapture());
  const availableShares = $derived(camera ? snapshot.cameras : snapshot.screens);
  const cameraPublication = $derived(camera ? publications[0] : undefined);
  const member = $derived(snapshot.members.find(({ connectionId }) => connectionId === snapshot.connectionId));
  const canReceive = $derived(Boolean(snapshot.channelId) && !member?.deafened && !member?.adminDeafened && !member?.afk);
  const hasSharePermission = $derived((camera ? snapshot.canUseCamera ?? snapshot.canShareScreen : snapshot.canShareScreen) !== false);
  const canShare = $derived(hasSharePermission && canReceive && !member?.adminMuted);
  const shares = $derived((availableShares ?? []).filter(({ connectionId }) => connectionId !== snapshot.connectionId));
  const cameraWatch = $derived(camera ? watched.values().next().value : undefined);
  const ownScreens = $derived(publications.map((entry) => {
    const share = snapshot.screens?.find(({ producerId }) => producerId === entry.producerId);
    const viewers = share?.viewerAccountIds?.map((accountId) => ({
      accountId,
      name: snapshot.members.find((member) => member.accountId === accountId)?.displayName ?? $_("screen.share.member"),
    }));
    return {
      id: entry.id,
      title: entry.title,
      stream: entry.preview,
      live: Boolean(entry.producerId && entry.channel === snapshot.channelId),
      viewerCount: share?.viewerCount,
      viewers,
      status: entry.failure || (!canShare ? $_("screen.share.paused")
        : !entry.producerId ? $_("screen.share.connecting") : ""),
      error: Boolean(entry.failure),
      edit: () => openSetup(entry),
      stop: () => stopPublication(entry),
      resume: canShare && entry.failure ? () => { entry.failure = ""; } : undefined,
      audio: (entry.output || (entry.capture instanceof NativeCapture && entry.settings.audio && entry.capture.hasAudio)) ? {
        muted: entry.audioMuted,
        volume: entry.audioVolume,
        toggleMute: () => entry.audioMuted ? setShareAudio(entry, entry.audioVolume || 100, false) : setShareAudio(entry, entry.audioVolume, true),
        setVolume: (volume: number, persist = true) => {
          setShareAudio(entry, volume, volume === 0);
          if (persist) rememberAudioVolume(volume);
        },
      } : undefined,
    };
  }));
  const screenEntries = $derived(shares.map((share) => {
    const number = share.screenNumber ?? 1;
    const name = presenter(share.connectionId);
    const title = number > 1 ? $_("screen.share.theirScreenNumbered", { name, number }) : $_("screen.share.theirScreen", { name });
    const watch = watched.get(share.producerId);
    return {
      id: share.producerId,
      title,
      viewerCount: share.viewerCount,
      stream: watch?.stream,
      loading: Boolean(watch && !watch.stream),
      disabled: !canReceive || stoppingReceiving || closing.has(share.producerId),
      watch: () => watchShare(share),
      stop: () => stopWatching(share.producerId),
    };
  }));

  $effect(() => {
    if (!setupOpen) untrack(clearDraft);
  });

  $effect(() => {
    const channel = snapshot.channelId;
    const live = availableShares ?? [];
    if (!canShare && !editing && setupOpen && !publishing) setupOpen = false;
    for (const entry of publications) {
      if (entry.channel !== channel || entry.connection !== snapshot.connectionId) {
        untrack(() => { void stopPublication(entry); });
        continue;
      }
      const present = live.some(({ producerId }) => producerId === entry.producerId);
      if (present) entry.seen = true;
      const ended = entry.seen && !present;
      if (!canShare) {
        entry.failure = "";
        if (entry.session) {
          if (camera || entry.capture instanceof NativeCapture) untrack(() => { void stopPublication(entry); });
          else untrack(() => { void closePublication(entry); });
        }
      } else if (entry.session && ended && !entry.editing) {
        if (camera) untrack(() => { void stopPublication(entry); });
        else untrack(() => { void closePublication(entry); });
      }
      if (canShare && !entry.session && !entry.starting && !entry.closing && !entry.editing && !entry.failure) {
        untrack(() => { void publish(entry); });
      }
    }
  });

  $effect(() => {
    if (!canReceive || (incoming && (incomingChannel !== snapshot.channelId || incomingConnection !== snapshot.connectionId))) {
      if (incoming) void stopReceiving();
      return;
    }
    for (const [id, { subscription }] of watched) {
      const share = shares.find(({ producerId }) => producerId === id);
      if (!share) void stopWatching(id);
      else subscription.setAudioProducer(share.audioProducerId);
    }
  });

  onMount(() => {
    canMixApplications = !native && !camera && supportsApplicationAudio();
    if (native) void nativeScreenCapabilities().then((caps) => {
      if (destroyed) return;
      nativeCapabilities = caps;
      if (!setupOpen) audioMode = availableAudioMode(captureDefaults.audioMode);
    }).catch((failure) => { if (!destroyed) error = messageFrom(failure); });
    void getCapturePreferences(source).then((saved) => {
      if (destroyed) return;
      captureDefaults = saved;
      if (!setupOpen && !publishing && !editing) {
        resolution = String(saved.resolution ?? 0);
        frameRate = String(saved.frameRate);
        videoKbps = saved.videoBitrate / 1000;
        audioMode = availableAudioMode(saved.audioMode);
      }
    }).catch(() => {});
    if (!camera || !navigator.mediaDevices?.addEventListener) return;
    const refresh = () => { if (setupOpen) void refreshCameras(); };
    navigator.mediaDevices.addEventListener("devicechange", refresh);
    return () => navigator.mediaDevices.removeEventListener("devicechange", refresh);
  });

  onDestroy(() => {
    destroyed = true;
    clearDraft();
    for (const entry of publications) {
      stopCapture(entry.capture);
      entry.output?.stop();
      entry.applicationAudio?.stop();
      void entry.session?.close();
    }
    void incoming?.close();
  });

  function media(failed: (message: string) => void): ScreenShareEngine {
    const { connectionId, channelId } = snapshot;
    return native
      ? new NativeScreenShareEngine({ connectionId, channelId: channelId! }, failed)
      : new BrowserScreenShareEngine(connectionId, channelId!, failed, source);
  }

  function stopCapture(stream?: ScreenCapture) {
    if (stream instanceof NativeCapture) stream.stop();
    else stream?.getTracks().forEach((track) => track.stop());
  }

  function captureAudio(stream?: ScreenCapture) {
    return stream instanceof NativeCapture ? undefined : stream?.getAudioTracks().find((track) => track.readyState === "live");
  }

  function onCaptureEnded(stream: ScreenCapture, handler: () => void) {
    const target = stream instanceof NativeCapture ? stream : stream.getVideoTracks()[0];
    target?.addEventListener("ended", handler, { once: true });
  }

  function clearDraft() {
    picking?.abort();
    if (draft && draft !== editing?.capture && !publications.some((entry) => entry.capture === draft)) stopCapture(draft);
    draft = undefined;
    editing = undefined;
    audioApplications = [];
    availableApplications = [];
    applicationError = "";
    loadingApplications = false;
  }

  function openSetup(entry?: Publication) {
    if (!canCapture || setupOpen || publishing || entry?.starting || entry?.closing) return;
    if (!native && !supportsWebRtc()) {
      error = $_("errors.noWebRtc");
      return;
    }
    clearDraft();
    setupVersion++;
    setupError = "";
    editing = entry;
    draft = entry?.capture;
    resolution = entry ? String(entry.settings.resolution ?? 0) : String(captureDefaults.resolution ?? 0);
    frameRate = String(entry?.settings.frameRate ?? captureDefaults.frameRate);
    videoKbps = entry ? entry.settings.videoBitrate / 1000 : captureDefaults.videoBitrate / 1000;
    audioMode = availableAudioMode(entry?.applicationAudio ? "applications"
      : entry?.settings.audio ? "source" : captureDefaults.audioMode);
    audioApplications = entry?.applicationAudio?.settings.map((application) => ({ ...application })) ?? [];
    availableApplications = audioApplications;
    audioKbps = String((entry?.settings.audioBitrate ?? 128000) / 1000);
    audioVolume = entry?.audioVolume ?? captureDefaults.audioVolume ?? 100;
    requestedAudio = entry?.requestedAudio ?? false;
    sourceHasAudio = draft instanceof NativeCapture ? draft.hasAudio : Boolean(captureAudio(draft));
    cameraDevice = (draft && trackDevice(draft)) || captureDefaults.deviceId || "";
    setupOpen = true;
    if (camera) void refreshCameras();
    if (audioMode === "applications") void refreshApplications();
  }

  async function refreshApplications() {
    const version = setupVersion;
    loadingApplications = true;
    applicationError = "";
    try {
      const applications = await listApplicationAudio();
      if (!setupOpen || version !== setupVersion) return;
      availableApplications = applications;
      audioApplications = audioApplications.filter(({ id }) => applications.some((application) => application.id === id));
    } catch (failure) {
      if (setupOpen && version === setupVersion) applicationError = messageFrom(failure);
    } finally {
      if (version === setupVersion) loadingApplications = false;
    }
  }

  function availableAudioMode(mode: AudioMode): AudioMode {
    if (mode === "applications" && canMixApplications) return "applications";
    if (mode !== "none" && canShareSourceAudio) return "source";
    return "none";
  }

  function changeAudioMode(mode: AudioMode | undefined) {
    if (!mode) return;
    audioMode = availableAudioMode(mode);
    if (audioMode === "applications" && !loadingApplications) void refreshApplications();
  }

  function selectApplication(application: ApplicationAudioSource, selected: boolean) {
    if (!selected) audioApplications = audioApplications.filter(({ id }) => id !== application.id);
    else if (!audioApplications.some(({ id }) => id === application.id)) audioApplications.push({ ...application, volume: 100 });
  }

  // Levels apply to a live share as they change, without saving or restarting it.
  function changeAudioVolume(volume: number) {
    audioVolume = volume;
    if (editing && (editing.output || editing.capture instanceof NativeCapture)) setShareAudio(editing, volume, false);
  }

  function changeApplicationVolume(id: string, volume: number) {
    const selected = audioApplications.find((application) => application.id === id);
    if (selected) selected.volume = volume;
    const current = editing?.applicationAudio?.settings.find((setting) => setting.id === id);
    if (!current) return;
    current.volume = volume;
    editing!.applicationAudio!.setVolume(id, volume);
  }

  function setShareAudio(entry: Publication, volume: number, muted: boolean) {
    entry.audioVolume = volume;
    entry.audioMuted = muted;
    entry.output?.set(volume, muted);
    entry.session?.setVolume?.(muted ? 0 : volume);
    if (editing === entry) audioVolume = volume;
  }

  function rememberAudioVolume(volume: number) {
    captureDefaults = { ...captureDefaults, audioVolume: volume };
    void saveCapturePreferences(source, captureDefaults).catch(() => {});
  }

  function trackDevice(stream: ScreenCapture) {
    return stream instanceof NativeCapture ? "" : stream.getVideoTracks()[0]?.getSettings().deviceId ?? "";
  }

  async function refreshCameras() {
    try {
      const devices = await navigator.mediaDevices.enumerateDevices();
      // Labels and ids stay hidden until camera permission is granted.
      cameraDevices = devices.filter(({ kind, deviceId }) => kind === "videoinput" && deviceId)
        .map(({ deviceId, label }, index) => ({ value: deviceId, label: label || $_("screen.share.unnamedCamera", { number: index + 1 }) }));
    } catch {
      cameraDevices = [];
    }
  }

  function changeCamera(device: string | undefined) {
    if (!device || device === cameraDevice) return;
    cameraDevice = device;
    if (draft) void selectSource();
  }

  function openCamera(device: string) {
    const video = { height: { ideal: Number(resolution) || 720 }, frameRate: { ideal: Number(frameRate) } };
    return navigator.mediaDevices.getUserMedia({ video: device ? { ...video, deviceId: { exact: device } } : video, audio: false });
  }

  async function selectSource() {
    if (!canCapture || choosing || publishing || (!canShare && !editing)) return;
    choosing = true;
    setupError = "";
    // Always ask for audio so switching audio modes later never means choosing the source again.
    const audio = !camera && canShareSourceAudio;
    const version = setupVersion;
    const selection = picking = new AbortController();
    const { connectionId, channelId } = snapshot;
    try {
      const device = cameraDevice;
      const stream = camera ? await openCamera(device).catch((failure) => {
        // A remembered camera may have been unplugged; fall back to the default one.
        if (device && failure instanceof DOMException && ["NotFoundError", "OverconstrainedError"].includes(failure.name)) return openCamera("");
        throw failure;
      }) : native && nativeCapabilities
        ? await chooseNativeScreen({ connectionId, channelId: channelId! }, nativeCapabilities, selection.signal)
        : await chooseScreen(audio);
      if (destroyed || !setupOpen || version !== setupVersion || snapshot.connectionId !== connectionId
          || snapshot.channelId !== channelId || (!canShare && !editing)) {
        stopCapture(stream);
        return;
      }
      if (draft !== editing?.capture) stopCapture(draft);
      draft = stream;
      requestedAudio = audio;
      if (camera) {
        cameraDevice = trackDevice(stream) || device;
        void refreshCameras();
      }
      sourceHasAudio = stream instanceof NativeCapture ? stream.hasAudio : Boolean(captureAudio(stream));
      onCaptureEnded(stream, () => {
        if (draft === stream && !publications.some((entry) => entry.capture === stream)) {
          stopCapture(stream);
          draft = undefined;
        }
      });
    } catch (failure) {
      if (!selection.signal.aborted && (camera || !(failure instanceof DOMException && failure.name === "NotAllowedError"))) {
        setupError = messageFrom(failure);
      }
    } finally {
      if (picking === selection) picking = undefined;
      choosing = false;
    }
  }

  async function submitShare(event: SubmitEvent) {
    event.preventDefault();
    const stream = draft;
    const channel = snapshot.channelId;
    if (!channel || !stream || publishing || videoKbps === undefined || (!canShare && !editing)) return;
    if (sourceAudio && !requestedAudio) return;
    const applications = audioMode === "applications" ? audioApplications.map((application) => ({ ...application })) : undefined;
    if (applications && (!applications.length || loadingApplications || applicationError)) return;
    const settings = {
      resolution: Number(resolution) || null, frameRate: Number(frameRate), videoBitrate: videoKbps * 1000,
      audio: audioMode !== "none", audioBitrate: Number(audioKbps) * 1000,
    };
    const entryBeingEdited = editing;
    const volume = audioVolume;
    let mix: ApplicationAudioMix | undefined;
    let output: ShareAudioOutput | undefined;
    let mixInUse = false;
    publishing = true;
    setupError = "";
    try {
      if (applications) {
        mix = await mixApplicationAudio(applications, () => {
          if (mixInUse) error = applicationAudioEnded;
          else setupError = applicationAudioEnded;
        });
        if (destroyed || !setupOpen || draft !== stream || snapshot.channelId !== channel ||
            (entryBeingEdited ? !publications.includes(entryBeingEdited) : !canShare)) return;
        if (mix.track.readyState !== "live") throw new Error($_("screen.share.applicationsGone"));
      }
      const input = !settings.audio ? undefined
        : mix?.track ?? captureAudio(stream);
      const muted = Boolean(entryBeingEdited?.audioMuted);
      if (input) output = new ShareAudioOutput(input, volume, muted);
      if (entryBeingEdited) {
        mixInUse = await editPublication(entryBeingEdited, stream, settings, mix, output, volume, muted);
      } else {
        let number = 1;
        while (publications.some(({ id }) => id === `local-${number}`)) number++;
        publications.push({
          id: `local-${number}`, title: number === 1 ? $_("screen.share.yourScreen") : $_("screen.share.yourScreenNumbered", { number }),
          channel, connection: snapshot.connectionId, capture: stream,
          preview: stream instanceof NativeCapture ? stream.preview : new MediaStream(stream.getVideoTracks()), settings, requestedAudio,
          applicationAudio: mix, output, audioVolume: volume, audioMuted: false,
          seen: false, starting: false, closing: false, editing: false, failure: "",
        });
        const entry = publications[publications.length - 1];
        watchCapture(entry, stream);
        await publish(entry);
        if (destroyed || !publications.includes(entry)) return;
        if (entry.failure) {
          publications = publications.filter(({ id }) => id !== entry.id);
          setupError = entry.failure;
          return;
        }
        mixInUse = true;
      }
      if (mixInUse && mix?.track.readyState === "ended") error = applicationAudioEnded;
      else if (error === applicationAudioEnded) error = "";
      captureDefaults = {
        resolution: settings.resolution, frameRate: settings.frameRate, videoBitrate: settings.videoBitrate, audioMode,
        ...(camera ? {} : { audioVolume: volume }), ...(camera && cameraDevice ? { deviceId: cameraDevice } : {}),
      };
      void saveCapturePreferences(source, captureDefaults).catch(() => {});
      setupOpen = false;
    } catch (failure) {
      setupError = messageFrom(failure);
    } finally {
      if (!mixInUse) {
        output?.stop();
        mix?.stop();
      }
      publishing = false;
    }
  }

  function watchCapture(entry: Publication, stream: ScreenCapture) {
    onCaptureEnded(stream, () => {
      if (entry.capture === stream && publications.includes(entry)) void stopPublication(entry);
    });
  }

  function outgoingCapture(capture: ScreenCapture, output?: ShareAudioOutput, volume = 100, muted = false) {
    return { capture, audioTrack: output?.track, volume: muted ? 0 : volume };
  }

  function updateProducer(entry: Publication, id: string | undefined) {
    if (id && id !== entry.producerId) {
      entry.producerId = id;
      entry.seen = false;
    }
  }

  async function editPublication(entry: Publication, stream: ScreenCapture, settings: ScreenSettings,
    mix: ApplicationAudioMix | undefined, output: ShareAudioOutput | undefined, volume: number, muted: boolean) {
    const previous = entry.capture;
    const session = entry.session;
    entry.editing = true;
    try {
      if (session && entry.producerId) {
        try {
          updateProducer(entry, await session.updateShare(outgoingCapture(stream, output, volume, muted), settings));
        } catch (failure) {
          if (entry.session === session) {
            try {
              updateProducer(entry, await session.updateShare(
                outgoingCapture(previous, entry.output, entry.audioVolume, entry.audioMuted), entry.settings));
            } catch {
              await closePublication(entry);
            }
          }
          throw failure;
        }
      }
      if (destroyed || !publications.includes(entry)) return false;
      // The old output is off the producer now; stop it before its input so its end is not announced.
      entry.output?.stop();
      entry.output = output;
      entry.audioVolume = volume;
      entry.audioMuted = muted;
      if (stream !== previous) {
        if (stream instanceof NativeCapture) entry.preview = stream.preview;
        else if (entry.preview instanceof MediaStream) {
          for (const track of entry.preview.getTracks()) entry.preview.removeTrack(track);
          for (const track of stream.getVideoTracks()) entry.preview.addTrack(track);
        }
        entry.capture = stream;
        watchCapture(entry, stream);
        stopCapture(previous);
      }
      entry.settings = settings;
      entry.requestedAudio = requestedAudio;
      entry.applicationAudio?.stop();
      entry.applicationAudio = mix;
      entry.failure = "";
      return true;
    } finally {
      entry.editing = false;
    }
  }

  async function publish(entry: Publication) {
    const { channel } = entry;
    if (channel !== snapshot.channelId || entry.connection !== snapshot.connectionId || destroyed || !canShare || entry.session || entry.starting || entry.closing) return;
    entry.starting = true;
    const session = media((message) => {
      if (entry.session !== session) return;
      if (camera) {
        error = message;
        void stopPublication(entry);
      } else {
        entry.failure = message;
        void closePublication(entry);
      }
    });
    entry.session = session;
    session.producerChanged?.((id) => { if (entry.session === session) updateProducer(entry, id); });
    try {
      const id = await session.share(outgoingCapture(entry.capture, entry.output, entry.audioVolume, entry.audioMuted), entry.settings);
      if (entry.session === session && snapshot.channelId === channel) updateProducer(entry, id);
    } catch (failure) {
      if (entry.session !== session) return;
      if (snapshot.channelId === channel && canShare) entry.failure = messageFrom(failure);
      await closePublication(entry);
    } finally {
      entry.starting = false;
    }
  }

  async function stopPublication(entry: Publication) {
    publications = publications.filter(({ id }) => id !== entry.id);
    if (editing === entry) setupOpen = false;
    stopCapture(entry.capture);
    entry.output?.stop();
    entry.applicationAudio?.stop();
    await closePublication(entry);
  }

  async function closePublication(entry: Publication) {
    const session = entry.session;
    if (!session) return;
    entry.closing = true;
    entry.session = undefined;
    entry.producerId = undefined;
    entry.seen = false;
    try {
      await session.close();
    } finally {
      entry.closing = false;
    }
  }

  async function watchShare(share: ScreenShare) {
    const id = share.producerId;
    if (!canReceive || stoppingReceiving || closing.has(id) || watched.has(id) || switchingCamera) return;
    if (camera && watched.size) {
      switchingCamera = true;
      try {
        await stopWatching(watched.keys().next().value!);
      } finally {
        switchingCamera = false;
      }
    }
    if (destroyed || !canReceive || stoppingReceiving || !shares.some(({ producerId }) => producerId === id)) return;
    error = "";
    if (!incoming) {
      const session = media((message) => {
        if (incoming !== session) return;
        error = message;
        void stopReceiving();
      });
      incomingChannel = snapshot.channelId;
      incomingConnection = snapshot.connectionId;
      incoming = session;
    }
    const subscription = incoming.watch(share);
    watched.set(id, { subscription });
    try {
      const stream = await subscription.stream;
      if (!destroyed && watched.get(id)?.subscription === subscription) watched.set(id, { subscription, stream });
    } catch (failure) {
      if (destroyed || watched.get(id)?.subscription !== subscription) return;
      error = camera ? messageFrom(failure) : `${presenter(share.connectionId)}’s screen: ${messageFrom(failure)}`;
      await stopWatching(id);
    }
  }

  async function stopWatching(id: string) {
    const entry = watched.get(id);
    if (!entry) return;
    closing.add(id);
    watched.delete(id);
    try {
      if (watched.size) await entry.subscription.close();
      else await stopReceiving();
    } finally {
      closing.delete(id);
    }
  }

  async function stopReceiving() {
    const session = incoming;
    incoming = undefined;
    incomingChannel = null;
    incomingConnection = null;
    stoppingReceiving = true;
    watched.clear();
    try {
      await session?.close();
    } finally {
      stoppingReceiving = false;
    }
  }

  function presenter(connectionId: string) {
    return snapshot.members.find((member) => member.connectionId === connectionId)?.displayName ?? $_("screen.share.member");
  }

  function showPreview(element: HTMLVideoElement, stream: ScreenVideo) {
    if (stream instanceof NativeScreenPlayback) return;
    element.srcObject = stream;
    return () => { element.srcObject = null; };
  }
</script>

{#if camera}
  {#if visible && (shares.length || cameraPublication?.producerId || cameraWatch || error)}
    <section class="camera-sharing" aria-label={$_("screen.share.cameraVideo")}>
      {#if shares.length}
        <div class="camera-actions">
          {#each shares as share (share.producerId)}
            {@const watching = watched.has(share.producerId)}
            <Button variant={watching ? "default" : "outline"}
              disabled={!canReceive || stoppingReceiving || switchingCamera || closing.size > 0}
              onclick={() => watching ? stopWatching(share.producerId) : watchShare(share)}>
              {#if watching}<X size={15} /> {$_("screenPopout.stopWatching")}
              {:else}<WatchIcon size={15} /> {$_("screen.share.watchCamera", { name: presenter(share.connectionId) })}{/if}
            </Button>
          {/each}
        </div>
      {/if}
      {#if cameraWatch?.stream || cameraPublication?.producerId}
        {@const stream = cameraWatch?.stream ?? cameraPublication!.preview}
        <video autoplay muted playsinline aria-label={cameraWatch?.stream ? $_("screen.share.sharedCamera") : $_("screen.share.cameraPreview")}
          {@attach (element) => showPreview(element, stream)}></video>
      {:else if cameraWatch}
        <p role="status">{$_("screen.share.openingCamera")}</p>
      {/if}
      {#if error}<p class="form-error" role="alert">{error}</p>{/if}
    </section>
  {/if}
{:else}
  <ScreenShareViewer entries={screenEntries} own={ownScreens} {inlineTarget} {visible} {error} />
{/if}

<!-- Phones get no camera button; one already sharing keeps it so the camera can still be turned off. -->
{#if cameraPublication || (visible && canCapture && snapshot.channelId && hasSharePermission && !(camera && mobileApp()))}
  <Portal to={controlsTarget ?? "body"}>
    <div class={[controlsTarget ? "contents" : "share-controls-fallback", camera && !cameraPublication && "mobile-hidden"]}>
      <Tooltip text={camera ? (cameraPublication ? $_("screen.share.cameraOff") : $_("screen.share.cameraOn")) : $_("screen.share.shareScreen")}>{#snippet child({ props })}
      <Button {...props} variant={cameraPublication ? "secondary" : "outline"} aria-pressed={camera ? Boolean(cameraPublication) : undefined}
        onclick={() => cameraPublication ? stopPublication(cameraPublication) : openSetup()}
        disabled={!cameraPublication && (!canShare || publishing)}>
        {#if cameraPublication}<StopIcon size={15} aria-hidden="true" />{:else}<CaptureIcon size={15} aria-hidden="true" />{/if}
        {camera ? $_("screen.share.camera") : publications.length ? $_("screen.share.another") : $_("screen.share.screenshare")}
      </Button>
      {/snippet}</Tooltip>
    </div>
  </Portal>
{/if}

<Modal bind:open={setupOpen} {title} description={camera ? $_("screen.share.cameraDescription")
    : editing ? $_("screen.share.editDescription") : $_("screen.share.description")}
    dismissible={!publishing}>
    <form class="dialog-form" bind:this={setupForm} onsubmit={submitShare}>
      {#if draft instanceof NativeCapture}
        {@const preview = draft.preview}
        <canvas aria-label={$_("screen.share.sourcePreview")} {@attach (element) => preview.attach(element)}></canvas>
      {:else if draft}
        {@const stream = draft}
        <video autoplay muted playsinline aria-label={$_("screen.share.sourcePreview")} {@attach (element) => showPreview(element, stream)}></video>
      {/if}
      {#if !camera || !draft}
        <Button type="button" variant="outline" onclick={selectSource} disabled={choosing || publishing}>
          <WatchIcon size={16} /> {camera ? (choosing ? $_("screen.share.openingCamera") : $_("screen.share.previewCamera"))
            : (choosing ? $_("screen.share.openingPicker") : draft ? $_("screen.share.changeSource") : $_("screen.share.chooseSource"))}
        </Button>
      {/if}
      {#if setupForm}
        <BitsConfig defaultPortalTo={setupForm}>
          <div class="capture-fields">
            {#if camera && cameraDevices.length > 1}
              <div class="camera-device">
                <SelectField label={$_("screen.share.cameraDevice")} options={cameraDevices}
                  bind:value={() => cameraDevice, changeCamera} disabled={choosing || publishing} />
              </div>
            {/if}
            <SelectField label={$_("screen.share.resolution")} options={camera ? cameraResolutions : screenResolutions} bind:value={resolution} disabled={publishing} />
            <SelectField label={$_("screen.share.frameRate")} options={frameRates} bind:value={frameRate} disabled={publishing} />
            <label>{$_("screen.share.videoBitrate")}
              <Input type="number" required min={camera ? 200 : 500} max={camera ? 6000 : 12000} step={100} bind:value={videoKbps} disabled={publishing} />
            </label>
            {#if canMixApplications}
              <SelectField label={$_("screen.share.audio")} options={audioModes} bind:value={() => audioMode, changeAudioMode} disabled={choosing || publishing} />
            {/if}
            {#if audioMode !== "none"}
              <SelectField label={$_("screen.share.audioBitrate")} options={audioBitrates} bind:value={audioKbps} disabled={publishing} />
            {/if}
          </div>
        </BitsConfig>
      {/if}
      {#if !camera && !canMixApplications && canShareSourceAudio}
        <Checkbox label={tabAudioOnly ? $_("screen.share.shareTabAudio") : $_("screen.share.shareAllAudio")} bind:checked={() => sourceAudio, (checked) => changeAudioMode(checked ? "source" : "none")}
          disabled={choosing || publishing} />
      {/if}
      {#if !camera && audioMode !== "none"}
        <SliderField label={$_("screen.share.audioVolume")} unit="%" bind:value={() => audioVolume, changeAudioVolume} disabled={publishing} />
      {/if}
      {#if audioMode === "applications"}
        <fieldset class="application-audio" disabled={publishing}>
          <legend>{$_("screen.share.applicationAudio")}</legend>
          <div class="application-audio-header">
            <p class="field-hint">{$_("screen.share.applicationHint")}</p>
            <Button type="button" size="sm" variant="outline" class="shrink-0" onclick={refreshApplications} disabled={loadingApplications || publishing}>
              {loadingApplications ? $_("screen.share.refreshing") : $_("screen.share.refreshApps")}
            </Button>
          </div>
          {#if applicationError}
            <p class="form-error" role="alert">{applicationError}</p>
          {:else if !loadingApplications && !availableApplications.length}
            <p class="field-hint" role="status">{$_("screen.share.noApplications")}</p>
          {/if}
          {#if availableApplications.length}
            <ul class="application-audio-list">
              {#each availableApplications as application (application.id)}
                {@const selected = audioApplications.find(({ id }) => id === application.id)}
                <li>
                  <Checkbox label={application.name} bind:checked={() => Boolean(selected), (checked) => selectApplication(application, checked)}
                    disabled={publishing} />
                  {#if selected}
                    <SliderField label={$_("screen.share.appVolume", { name: application.name })} unit="%" bind:value={() => selected.volume, (volume) => changeApplicationVolume(application.id, volume)} disabled={publishing} />
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        </fieldset>
      {:else if !camera && !canShareSourceAudio}
        <p class="field-hint">{$_("screen.share.linuxNoSource")}{#if canMixApplications} {$_("screen.share.chooseApplications")}{/if}</p>
      {:else if sourceAudio && !draft}
        <p class="field-hint">{$_("screen.share.audioDepends")}</p>
      {:else if sourceAudio && draft && !requestedAudio}
        <p class="field-hint">{$_("screen.share.chooseAgain")}</p>
      {:else if sourceAudio && draft && !sourceHasAudio}
        <p class="field-hint">{$_("screen.share.videoOnly")}</p>
      {:else if sourceAudio}
        <p class="field-hint">{tabAudioOnly ? $_("screen.share.tabAudioHint") : $_("screen.share.allAudioHint")}</p>
      {/if}
      {#if setupError}<p class="form-error" role="alert">{setupError}</p>{/if}
      <div class="dialog-actions">
        <Button type="button" variant="outline" onclick={() => { setupOpen = false; }} disabled={publishing}>{$_("common.cancel")}</Button>
        <Button type="submit" variant="default" disabled={!draft || choosing || publishing || (sourceAudio && !requestedAudio) ||
          (audioMode === "applications" && (!audioApplications.length || loadingApplications || Boolean(applicationError)))}>
          {publishing ? (editing ? $_("common.saving") : $_("screen.share.starting")) : editing ? $_("common.saveChanges") : camera ? $_("screen.share.startCamera") : $_("screen.share.goLive")}
        </Button>
      </div>
    </form>
</Modal>

<style>
  .camera-sharing { border-bottom: 1px solid var(--border); }
  .camera-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .camera-actions, .camera-sharing p { padding: 8px var(--ui-gap); }
  .share-controls-fallback { position: fixed; z-index: 41; top: 12px; right: 12px; display: flex; gap: 6px; }
  @media (max-width: 760px) { .mobile-hidden { display: none; } }
  video, canvas {
    display: block;
    width: 100%;
    max-height: 38dvh;
    background: #111;
    border-radius: var(--radius-md);
    object-fit: contain;
  }
  .capture-fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
  .camera-device { grid-column: 1 / -1; }
  .application-audio { display: grid; min-width: 0; gap: 6px; }
  .application-audio legend { font-size: .875rem; font-weight: 500; }
  .application-audio-header { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .application-audio-list { display: grid; max-height: 11rem; overflow-y: auto; padding: 0 8px 0 2px; }
  .application-audio-list li { min-width: 0; padding: 4px 0; border-bottom: 1px solid var(--border); overflow-wrap: anywhere; }
</style>
