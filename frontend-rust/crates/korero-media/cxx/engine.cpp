#include "korero-media/cxx/engine.hpp"
#include "korero-media/src/ffi.rs.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <numbers>
#include <stdexcept>
#include <thread>
#include <vector>

#include <deque>

#include <api/audio/builtin_audio_processing_builder.h>
#include <api/audio/create_audio_device_module.h>
#include <api/audio_codecs/builtin_audio_decoder_factory.h>
#include <api/audio_codecs/builtin_audio_encoder_factory.h>
#include <api/audio_options.h>
#include <api/create_peerconnection_factory.h>
#include <api/environment/environment_factory.h>
#include <api/make_ref_counted.h>
#include <api/media_stream_interface.h>
#include <api/video_codecs/video_decoder_factory_template.h>
#include <api/video_codecs/video_decoder_factory_template_libvpx_vp8_adapter.h>
#include <api/video_codecs/video_encoder_factory_template.h>
#include <api/video_codecs/video_encoder_factory_template_libvpx_vp8_adapter.h>
#include <modules/audio_device/include/audio_device_data_observer.h>
#include <modules/audio_device/include/audio_device_default.h>
#include <modules/audio_processing/audio_buffer.h>
#include <rtc_base/thread.h>

#include "Consumer.hpp"
#include "Device.hpp"
#include "MediaSoupClientErrors.hpp"
#include "Producer.hpp"
#include "Transport.hpp"
#include "mediasoupclient.hpp"

namespace korero_media {

using json = nlohmann::json;

namespace {

std::string to_string(rust::Str text) {
  return std::string(text.data(), text.size());
}

float peak(const void* samples, size_t count, size_t bytes_per_sample, size_t channels) {
  if (bytes_per_sample != 2 * channels) return 0;
  auto pcm = static_cast<const int16_t*>(samples);
  int top = 0;
  for (size_t i = 0; i < count * channels; i++) top = std::max(top, std::abs(int(pcm[i])));
  return float(top) / 32768.0f;
}

void raise(std::atomic<float>& level, float value) {
  float current = level.load(std::memory_order_relaxed);
  while (value > current && !level.compare_exchange_weak(current, value, std::memory_order_relaxed)) {
  }
}

}  // namespace

// Peak levels of what the audio device captures and plays, read by the UI for the "transmitting"
// indicator and by tests to prove audio arrived.
class LevelMeter {
 public:
  std::atomic<float> input{0};
  std::atomic<float> output{0};
};

class LevelObserver : public webrtc::AudioDeviceDataObserver {
 public:
  explicit LevelObserver(LevelMeter* meter) : meter(meter) {}
  void OnCaptureData(const void* samples, size_t count, size_t bytes, size_t channels, uint32_t) override {
    raise(meter->input, peak(samples, count, bytes, channels));
  }
  void OnRenderData(const void* samples, size_t count, size_t bytes, size_t channels, uint32_t) override {
    raise(meter->output, peak(samples, count, bytes, channels));
  }

 private:
  LevelMeter* meter;
};

// An audio device without hardware: it "records" a 440 Hz tone and plays into nothing, every
// 10 ms. Tests use it to send real Opus audio through the server and measure what comes back.
class SyntheticAudioDevice : public webrtc::webrtc_impl::AudioDeviceModuleDefault<webrtc::AudioDeviceModule> {
 public:
  ~SyntheticAudioDevice() override { stop(); }

  int32_t RegisterAudioCallback(webrtc::AudioTransport* callback) override {
    std::lock_guard<std::mutex> lock(mutex);
    transport = callback;
    return 0;
  }
  int32_t Init() override {
    if (!thread.joinable()) {
      running = true;
      thread = std::thread([this] { run(); });
    }
    return 0;
  }
  int32_t Terminate() override {
    stop();
    return 0;
  }
  int16_t PlayoutDevices() override { return 1; }
  int16_t RecordingDevices() override { return 1; }
  int32_t PlayoutDeviceName(uint16_t, char name[webrtc::kAdmMaxDeviceNameSize], char guid[webrtc::kAdmMaxGuidSize]) override {
    snprintf(name, webrtc::kAdmMaxDeviceNameSize, "Synthetic output");
    snprintf(guid, webrtc::kAdmMaxGuidSize, "synthetic-output");
    return 0;
  }
  int32_t RecordingDeviceName(uint16_t, char name[webrtc::kAdmMaxDeviceNameSize], char guid[webrtc::kAdmMaxGuidSize]) override {
    snprintf(name, webrtc::kAdmMaxDeviceNameSize, "Synthetic tone");
    snprintf(guid, webrtc::kAdmMaxGuidSize, "synthetic-tone");
    return 0;
  }
  int32_t PlayoutIsAvailable(bool* available) override {
    *available = true;
    return 0;
  }
  int32_t RecordingIsAvailable(bool* available) override {
    *available = true;
    return 0;
  }
  int32_t StartPlayout() override {
    playing = true;
    return 0;
  }
  int32_t StopPlayout() override {
    playing = false;
    return 0;
  }
  bool Playing() const override { return playing; }
  int32_t StartRecording() override {
    recording = true;
    return 0;
  }
  int32_t StopRecording() override {
    recording = false;
    return 0;
  }
  bool Recording() const override { return recording; }

 private:
  static constexpr uint32_t kRate = 48000;
  static constexpr size_t kFrames = kRate / 100;

  void stop() {
    running = false;
    if (thread.joinable()) thread.join();
  }

  void run() {
    std::vector<int16_t> capture(kFrames), render(kFrames * 2);
    uint64_t sample = 0;
    auto next = std::chrono::steady_clock::now();
    while (running) {
      next += std::chrono::milliseconds(10);
      {
        std::lock_guard<std::mutex> lock(mutex);
        if (transport && recording) {
          for (auto& value : capture) {
            value = int16_t(0.3 * 32767 * std::sin(2 * std::numbers::pi * 440 * double(sample++) / kRate));
          }
          uint32_t level = 0;
          transport->RecordedDataIsAvailable(capture.data(), kFrames, 2, 1, kRate, 0, 0, 0, false, level);
        }
        if (transport && playing) {
          size_t written = 0;
          int64_t elapsed = 0, ntp = 0;
          transport->NeedMorePlayData(kFrames, 2, 1, kRate, render.data(), written, &elapsed, &ntp);
        }
      }
      std::this_thread::sleep_until(next);
    }
  }

  std::mutex mutex;
  webrtc::AudioTransport* transport = nullptr;
  std::atomic<bool> running{false}, playing{false}, recording{false};
  std::thread thread;
};


// The microphone's transmit decision: input level, input mode, noise gate and speaking
// detection. A port of `frontend/src/lib/media/voice-processor.js`, run on each capture frame
// (10 ms) instead of each 128-sample render quantum.
class VoiceGate {
 public:
  VoiceGate() {
    config.mode = TransmitMode::Open;
    config.input_level = 1;
    config.activity_threshold = 0.08f;
    config.activity_hold_ms = 250;
    config.noise_gate = false;
    config.gate_threshold_db = -45;
    config.gate_attenuation_db = 30;
    config.gate_hold_ms = 150;
  }

  void configure(const TransmitConfig& next) {
    std::lock_guard<std::mutex> lock(mutex);
    if (next.mode != config.mode || next.input_level != config.input_level) {
      activity_until = 0;
      automatic_active = false;
      automatic_level = 0;
      has_noise_floor = false;
      quietest_level = INFINITY;
      loudest_level = 0;
      noise_window_end = 0;
    } else if (next.mode != TransmitMode::Automatic) {
      activity_until = 0;
    }
    config = next;
    gate_until = 0;
    gate_open = false;
  }

  void set_talking(bool value) { talking.store(value, std::memory_order_relaxed); }

  TransmitState take_state() {
    TransmitState state;
    state.speaking = speaking.load(std::memory_order_relaxed);
    state.open = open.load(std::memory_order_relaxed);
    state.level = peak.exchange(0, std::memory_order_relaxed);
    return state;
  }

  // `channels` holds `frames` samples per channel; a sample times `scale` is in -1..1. The first
  // channel decides; every channel gets the same gain.
  void process(float* const* channels, size_t channel_count, size_t frames, int rate, float scale) {
    if (!channel_count || !frames || rate <= 0) return;
    std::lock_guard<std::mutex> lock(mutex);
    const float* input = channels[0];
    const double duration = double(frames) / rate;
    const float level = config.input_level;
    float raw_peak = 0, sum = 0;
    for (size_t i = 0; i < frames; i++) {
      float sample = input[i] * scale;
      raw_peak = std::max(raw_peak, std::abs(sample));
      sum += sample * sample;
    }
    raise(peak, raw_peak);

    const auto mode = config.mode;
    const bool needs_talk = mode == TransmitMode::PushToTalk || mode == TransmitMode::ToggleToTalk;
    if (needs_talk && !talking.load(std::memory_order_relaxed)) {
      gain = 0;
      for (size_t c = 0; c < channel_count; c++) std::fill(channels[c], channels[c] + frames, 0.0f);
      speaking_until = 0;
      speaking.store(false, std::memory_order_relaxed);
      open.store(false, std::memory_order_relaxed);
      now += duration;
      return;
    }

    bool active = true;
    if (mode == TransmitMode::Automatic || mode == TransmitMode::Activity) {
      bool above;
      if (mode == TransmitMode::Automatic) {
        above = automatic_above_threshold(std::sqrt(sum / frames) * level, duration);
      } else {
        above = raw_peak * level >= config.activity_threshold;
      }
      if (above) activity_until = now + config.activity_hold_ms / 1000.0;
      active = above || now < activity_until;
      if (mode == TransmitMode::Automatic) automatic_active = active;
    }
    float target = active ? 1 : 0;
    if (config.noise_gate) {
      const float threshold = std::pow(10.0f, (config.gate_threshold_db - (gate_open ? 3 : 0)) / 20);
      const bool above_gate = raw_peak * level >= threshold;
      if (above_gate) gate_until = now + config.gate_hold_ms / 1000.0;
      gate_open = above_gate || now < gate_until;
      if (!gate_open) target *= std::pow(10.0f, -config.gate_attenuation_db / 20);
    }
    const float step = (target - gain) / frames;
    for (size_t c = 0; c < channel_count; c++) {
      float* samples = channels[c];
      for (size_t i = 0; i < frames; i++) samples[i] *= level * (gain + step * (i + 1));
    }
    gain = target;

    // Matches the server's audio level observer, so the local indicator agrees with what others
    // see.
    float output_power = 0;
    for (size_t i = 0; i < frames; i++) output_power += (channels[0][i] * scale) * (channels[0][i] * scale);
    if (std::sqrt(output_power / frames) >= kSpeakingLevel) speaking_until = now + kSpeakingHoldSeconds;
    speaking.store(now < speaking_until, std::memory_order_relaxed);
    open.store(active, std::memory_order_relaxed);
    now += duration;
  }

 private:
  static constexpr double kNoiseWindowSeconds = 0.3;
  static constexpr double kSettlingSeconds = 0.03;
  static constexpr float kMaximumBackgroundLevel = 0.025f;
  static constexpr float kMinimumOpenLevel = 0.004f;
  static constexpr float kMinimumCloseLevel = 0.0025f;
  static constexpr float kSpeakingLevel = 0.0017782794f;  // -55 dBFS
  static constexpr double kSpeakingHoldSeconds = 0.3;

  // Tracks the background level over 300 ms windows and opens well above it.
  bool automatic_above_threshold(float rms, double duration) {
    automatic_level += (rms - automatic_level) * float(1 - std::exp(-duration / 0.008));
    if (noise_window_end == 0) noise_window_end = now + kSettlingSeconds + kNoiseWindowSeconds;
    if (now >= noise_window_end) {
      const float quietest = quietest_level;
      // Pauses lower the estimate quickly. Raising it requires low, steady sound.
      if (quietest <= kMaximumBackgroundLevel) {
        if (!has_noise_floor) {
          noise_floor = quietest;
          has_noise_floor = true;
        } else if (quietest < noise_floor) {
          noise_floor += (quietest - noise_floor) * 0.5f;
        } else if (loudest_level <= quietest * 1.5f) {
          noise_floor += (quietest - noise_floor) * 0.25f;
        }
      }
      quietest_level = INFINITY;
      loudest_level = 0;
      noise_window_end = now + kNoiseWindowSeconds;
    }
    if (now >= noise_window_end - kNoiseWindowSeconds) {
      quietest_level = std::min(quietest_level, automatic_level);
      loudest_level = std::max(loudest_level, automatic_level);
    }
    if (!has_noise_floor) return automatic_level >= (automatic_active ? 0.007f : 0.012f);
    const float threshold = automatic_active ? std::max(kMinimumCloseLevel, noise_floor * 1.5f)
                                             : std::max(kMinimumOpenLevel, noise_floor * 2.5f);
    return automatic_level >= threshold;
  }

  std::mutex mutex;
  TransmitConfig config;
  std::atomic<bool> talking{false}, speaking{false}, open{false};
  std::atomic<float> peak{0};
  // Audio-thread state, under `mutex`.
  double now = 0;
  double activity_until = 0, gate_until = 0, speaking_until = 0, noise_window_end = 0;
  bool automatic_active = false, gate_open = false, has_noise_floor = false;
  float automatic_level = 0, noise_floor = 0, quietest_level = INFINITY, loudest_level = 0, gain = 0;
};

namespace {

// Runs the gate inside WebRTC's audio processing, after echo cancellation, noise suppression and
// gain control, as the web client's worklet runs after getUserMedia's processing.
class GateProcessor : public webrtc::CustomProcessing {
 public:
  explicit GateProcessor(std::shared_ptr<VoiceGate> gate) : gate(std::move(gate)) {}
  void Initialize(int sample_rate_hz, int) override { rate = sample_rate_hz; }
  // AudioBuffer holds floats on the 16-bit scale.
  void Process(webrtc::AudioBuffer* audio) override {
    gate->process(audio->channels(), audio->num_channels(), audio->num_frames(), rate, 1.0f / 32768);
  }
  std::string ToString() const override { return "KoreroVoiceGate"; }

 private:
  std::shared_ptr<VoiceGate> gate;
  int rate = 48000;
};

void list_devices(webrtc::AudioDeviceModule& module, bool input, rust::Vec<DeviceInfo>& devices) {
  int16_t count = input ? module.RecordingDevices() : module.PlayoutDevices();
  for (int16_t i = 0; i < count; i++) {
    auto index = static_cast<uint16_t>(i);
    char name[webrtc::kAdmMaxDeviceNameSize] = {0};
    char guid[webrtc::kAdmMaxGuidSize] = {0};
    int32_t result = input ? module.RecordingDeviceName(index, name, guid) : module.PlayoutDeviceName(index, name, guid);
    if (result == 0) devices.push_back(DeviceInfo{rust::String::lossy(name), rust::String::lossy(guid), index});
  }
}

webrtc::scoped_refptr<webrtc::AudioDeviceModule> create_device(bool synthetic) {
  if (synthetic) return webrtc::make_ref_counted<SyntheticAudioDevice>();
  return webrtc::CreateAudioDeviceModule(webrtc::CreateEnvironment(), webrtc::AudioDeviceModule::kPlatformDefaultAudio);
}

bool select_device(webrtc::AudioDeviceModule& module, bool input, int32_t index, [[maybe_unused]] bool synthetic) {
  auto select_index = [&](uint16_t device) {
    return (input ? module.SetRecordingDevice(device) : module.SetPlayoutDevice(device)) == 0;
  };
  if (index >= 0 && select_index(static_cast<uint16_t>(index))) return true;
#if defined(WEBRTC_WIN)
  if (!synthetic) {
    auto device = webrtc::AudioDeviceModule::kDefaultDevice;
    return (input ? module.SetRecordingDevice(device) : module.SetPlayoutDevice(device)) == 0;
  }
#endif
  return select_index(0);
}

const char* microphone_error([[maybe_unused]] bool synthetic) {
#if defined(WEBRTC_WIN)
  if (!synthetic) {
    return "Couldn't open the microphone. Check the device and turn on Let desktop apps access your microphone in Windows Microphone settings.";
  }
#endif
  return "Could not access the microphone.";
}

}  // namespace

// Forwards to the gate what the monitor's device records, and plays the gated result back.
class MonitorTransport : public webrtc::AudioTransport {
 public:
  explicit MonitorTransport(std::shared_ptr<VoiceGate> gate) : gate(std::move(gate)) {}

  int32_t RecordedDataIsAvailable(const void* samples, size_t count, size_t bytes_per_sample, size_t channels,
                                  uint32_t rate, uint32_t, int32_t, uint32_t, bool, uint32_t& new_mic_level) override {
    new_mic_level = 0;
    if (bytes_per_sample != 2 * channels || channels == 0) return 0;
    auto pcm = static_cast<const int16_t*>(samples);
    buffer.resize(count);
    for (size_t i = 0; i < count; i++) buffer[i] = pcm[i * channels];
    float* data = buffer.data();
    gate->process(&data, 1, count, int(rate), 1.0f / 32768);
    std::lock_guard<std::mutex> lock(mutex);
    capture_rate = rate;
    queue.insert(queue.end(), buffer.begin(), buffer.end());
    // Keep the delay short: drop what playback hasn't taken after 200 ms.
    size_t limit = rate / 5;
    if (queue.size() > limit) queue.erase(queue.begin(), queue.begin() + (queue.size() - limit));
    return 0;
  }

  int32_t NeedMorePlayData(size_t count, size_t bytes_per_sample, size_t channels, uint32_t rate, void* samples,
                           size_t& written, int64_t* elapsed_ms, int64_t* ntp_ms) override {
    written = count;
    if (elapsed_ms) *elapsed_ms = -1;
    if (ntp_ms) *ntp_ms = -1;
    auto pcm = static_cast<int16_t*>(samples);
    if (bytes_per_sample != 2 * channels || channels == 0) return 0;
    std::lock_guard<std::mutex> lock(mutex);
    // Nearest-sample rate conversion is enough to hear yourself.
    double step = capture_rate && rate ? double(capture_rate) / rate : 1.0;
    for (size_t i = 0; i < count; i++) {
      float value = 0;
      size_t index = size_t(position);
      if (index < queue.size()) value = queue[index];
      position += step;
      auto sample = int16_t(std::clamp(value, -32768.0f, 32767.0f));
      for (size_t c = 0; c < channels; c++) pcm[i * channels + c] = sample;
    }
    size_t used = std::min(size_t(position), queue.size());
    queue.erase(queue.begin(), queue.begin() + used);
    position -= double(size_t(position));
    return 0;
  }

  void PullRenderData(int, int, size_t, size_t, void*, int64_t*, int64_t*) override {}

 private:
  std::shared_ptr<VoiceGate> gate;
  std::vector<float> buffer;
  std::mutex mutex;
  std::deque<float> queue;
  uint32_t capture_rate = 0;
  double position = 0;
};

// Forwards mediasoupclient's transport callbacks to Rust.
class Listener : public mediasoupclient::SendTransport::Listener,
                 public mediasoupclient::Producer::Listener,
                 public mediasoupclient::Consumer::Listener {
 public:
  Listener(Callbacks& callbacks, std::shared_ptr<Responder> responses) : callbacks(callbacks), responses(responses) {}

  std::future<void> OnConnect(mediasoupclient::Transport* transport, const json& dtls) override {
    std::promise<void> promise;
    auto future = promise.get_future();
    auto request = responses->add_connect(std::move(promise));
    callbacks.connect(request, transport->GetId(), dtls.dump());
    return future;
  }
  void OnConnectionStateChange(mediasoupclient::Transport* transport, const std::string& state) override {
    callbacks.connection_state(transport->GetId(), state);
  }
  std::future<std::string> OnProduce(mediasoupclient::SendTransport* transport, const std::string& kind, json rtp_parameters, const json&) override {
    std::promise<std::string> promise;
    auto future = promise.get_future();
    auto request = responses->add_produce(std::move(promise));
    callbacks.produce(request, transport->GetId(), kind, rtp_parameters.dump());
    return future;
  }
  std::future<std::string> OnProduceData(mediasoupclient::SendTransport*, const json&, const std::string&, const std::string&, const json&) override {
    std::promise<std::string> promise;
    promise.set_exception(std::make_exception_ptr(std::runtime_error("Data channels are not supported.")));
    return promise.get_future();
  }
  void OnTransportClose(mediasoupclient::Producer*) override {}
  void OnTransportClose(mediasoupclient::Consumer*) override {}

 private:
  Callbacks& callbacks;
  std::shared_ptr<Responder> responses;
};

// The receive transport has the same callbacks except produce; mediasoupclient wants a distinct
// listener type for it.
class RecvListener : public mediasoupclient::RecvTransport::Listener {
 public:
  explicit RecvListener(korero_media::Listener& inner) : inner(inner) {}
  std::future<void> OnConnect(mediasoupclient::Transport* transport, const json& dtls) override {
    return inner.OnConnect(transport, dtls);
  }
  void OnConnectionStateChange(mediasoupclient::Transport* transport, const std::string& state) override {
    inner.OnConnectionStateChange(transport, state);
  }

 private:
  korero_media::Listener& inner;
};

// Responder ----------------------------------------------------------------------------------

uint64_t Responder::add_connect(std::promise<void> promise) {
  std::lock_guard<std::mutex> lock(mutex);
  connects.emplace(++next, std::move(promise));
  return next;
}

uint64_t Responder::add_produce(std::promise<std::string> promise) {
  std::lock_guard<std::mutex> lock(mutex);
  produces.emplace(++next, std::move(promise));
  return next;
}

void Responder::resolve_connect(uint64_t request, rust::Str error) const {
  std::lock_guard<std::mutex> lock(mutex);
  auto it = connects.find(request);
  if (it == connects.end()) return;
  if (error.empty()) it->second.set_value();
  else it->second.set_exception(std::make_exception_ptr(std::runtime_error(to_string(error))));
  connects.erase(it);
}

void Responder::resolve_produce(uint64_t request, rust::Str producer_id, rust::Str error) const {
  std::lock_guard<std::mutex> lock(mutex);
  auto it = produces.find(request);
  if (it == produces.end()) return;
  if (error.empty()) it->second.set_value(to_string(producer_id));
  else it->second.set_exception(std::make_exception_ptr(std::runtime_error(to_string(error))));
  produces.erase(it);
}

void Responder::fail_all(rust::Str error) const {
  std::lock_guard<std::mutex> lock(mutex);
  auto failure = std::make_exception_ptr(std::runtime_error(to_string(error)));
  for (auto& [_, promise] : connects) promise.set_exception(failure);
  for (auto& [_, promise] : produces) promise.set_exception(failure);
  connects.clear();
  produces.clear();
}

// Engine -------------------------------------------------------------------------------------

Engine::Engine(rust::Box<Callbacks> callbacks_, bool use_synthetic)
    : callbacks(std::move(callbacks_)), responses(std::make_shared<Responder>()), synthetic(use_synthetic) {
  static std::once_flag initialized;
  std::call_once(initialized, [] { mediasoupclient::Initialize(); });

  network = webrtc::Thread::CreateWithSocketServer();
  worker = webrtc::Thread::Create();
  signaling = webrtc::Thread::Create();
  network->SetName("korero-rtc-network", nullptr);
  worker->SetName("korero-rtc-worker", nullptr);
  signaling->SetName("korero-rtc-signaling", nullptr);
  if (!network->Start() || !worker->Start() || !signaling->Start()) {
    throw std::runtime_error("Couldn't start the WebRTC threads.");
  }

  meter = std::make_unique<LevelMeter>();
  gate = std::make_shared<VoiceGate>();
  adm = std::make_unique<webrtc::scoped_refptr<webrtc::AudioDeviceModule>>();
  // The audio device belongs to the worker thread.
  worker->BlockingCall([&] {
    auto base = create_device(synthetic);
    if (base) *adm = webrtc::CreateAudioDeviceWithDataObserver(base, std::make_unique<LevelObserver>(meter.get()));
  });
  if (!*adm) throw std::runtime_error("No audio device is available.");

  factory = std::make_unique<webrtc::scoped_refptr<webrtc::PeerConnectionFactoryInterface>>(webrtc::CreatePeerConnectionFactory(
      network.get(), worker.get(), signaling.get(), *adm, webrtc::CreateBuiltinAudioEncoderFactory(),
      webrtc::CreateBuiltinAudioDecoderFactory(),
      std::make_unique<webrtc::VideoEncoderFactoryTemplate<webrtc::LibvpxVp8EncoderTemplateAdapter>>(),
      std::make_unique<webrtc::VideoDecoderFactoryTemplate<webrtc::LibvpxVp8DecoderTemplateAdapter>>(), nullptr,
      webrtc::BuiltinAudioProcessingBuilder()
          .SetCapturePostProcessing(std::make_unique<GateProcessor>(gate))
          .Build(webrtc::CreateEnvironment())));
  if (!*factory) {
    worker->BlockingCall([&] { adm.reset(); });
    throw std::runtime_error("Couldn't create the WebRTC factory.");
  }

  device = std::make_unique<mediasoupclient::Device>();
  listener = std::make_unique<Listener>(*callbacks, responses);
  recv_listener = std::make_unique<RecvListener>(*listener);
}

Engine::~Engine() {
  responses->fail_all("The voice engine closed.");
  close_transport(true);
  close_transport(false);
  device.reset();
  microphone.reset();
  factory.reset();
  worker->BlockingCall([&] { adm.reset(); });
  signaling->Stop();
  worker->Stop();
  network->Stop();
}

std::shared_ptr<Responder> Engine::responder() const {
  return responses;
}

static mediasoupclient::PeerConnection::Options peer_options(webrtc::PeerConnectionFactoryInterface* factory) {
  mediasoupclient::PeerConnection::Options options;
  options.factory = factory;
  return options;
}

rust::String Engine::load(rust::Str router_rtp_capabilities) {
  if (!device->IsLoaded()) {
    auto options = peer_options(factory->get());
    device->Load(json::parse(to_string(router_rtp_capabilities)), &options);
  }
  return device->GetRtpCapabilities().dump();
}

bool Engine::can_produce_audio() const {
  return device->IsLoaded() && device->CanProduce("audio");
}

void Engine::create_transport(bool is_send, rust::Str options_text) {
  close_transport(is_send);
  auto options = json::parse(to_string(options_text));
  auto peer = peer_options(factory->get());
  auto id = options.at("id").get<std::string>();
  if (is_send) {
    send = device->CreateSendTransport(listener.get(), id, options.at("iceParameters"), options.at("iceCandidates"),
                                       options.at("dtlsParameters"), &peer);
  } else {
    recv = device->CreateRecvTransport(recv_listener.get(), id, options.at("iceParameters"), options.at("iceCandidates"),
                                       options.at("dtlsParameters"), &peer);
  }
}

void Engine::close_producer() {
  if (producer) {
    producer->Close();
    delete producer;
    producer = nullptr;
  }
  microphone.reset();
}

void Engine::close_transport(bool is_send) {
  if (is_send) {
    close_producer();
    if (send) {
      send->Close();
      delete send;
      send = nullptr;
    }
  } else {
    for (auto& [_, consumer] : consumers) {
      consumer->Close();
      delete consumer;
    }
    consumers.clear();
    if (recv) {
      recv->Close();
      delete recv;
      recv = nullptr;
    }
  }
}

rust::String Engine::transport_stats(bool is_send) const {
  mediasoupclient::Transport* transport = is_send ? static_cast<mediasoupclient::Transport*>(send) : recv;
  if (!transport) throw std::runtime_error("No transport.");
  return transport->GetStats().dump();
}

void Engine::restart_ice(bool is_send, rust::Str ice_parameters) {
  mediasoupclient::Transport* transport = is_send ? static_cast<mediasoupclient::Transport*>(send) : recv;
  if (!transport) throw std::runtime_error("No transport.");
  transport->RestartIce(json::parse(to_string(ice_parameters)));
}

rust::String Engine::produce_audio(const AudioSettings& settings, uint32_t max_bitrate) {
  if (!send) throw std::runtime_error("No send transport.");
  close_producer();
#if defined(WEBRTC_WIN)
  // WebRTC logs WASAPI initialization failures without failing the producer. Check capture
  // here so a blocked microphone reports a send error while the receive side stays usable.
  if (!synthetic && !worker->BlockingCall([&] {
        bool available = false;
        return (*adm)->Recording() || ((*adm)->RecordingIsAvailable(&available) == 0 && available);
      })) {
    throw std::runtime_error(microphone_error(false));
  }
#endif
  webrtc::AudioOptions options;
  options.echo_cancellation = settings.echo_cancellation;
  options.noise_suppression = settings.noise_suppression;
  options.auto_gain_control = settings.auto_gain_control;
  options.highpass_filter = settings.high_pass_filter;
  auto source = (*factory)->CreateAudioSource(options);
  microphone = std::make_unique<webrtc::scoped_refptr<webrtc::AudioTrackInterface>>(
      (*factory)->CreateAudioTrack("microphone", source.get()));
  std::vector<webrtc::RtpEncodingParameters> encodings(1);
  encodings[0].max_bitrate_bps = int(max_bitrate);
  // As the web client: mono Opus with DTX and in-band FEC, 20 ms packets.
  json codec_options = {
      {"opusStereo", false}, {"opusDtx", true}, {"opusFec", true}, {"opusMaxAverageBitrate", 128000u}, {"opusPtime", 20u}};
  producer = send->Produce(listener.get(), microphone->get(), &encodings, &codec_options, nullptr);
  return producer->GetId();
}

void Engine::set_max_bitrate(uint32_t max_bitrate) {
  if (!producer) return;
  auto sender = producer->GetRtpSender();
  auto parameters = sender->GetParameters();
  if (parameters.encodings.empty()) return;
  parameters.encodings[0].max_bitrate_bps = int(max_bitrate);
  auto result = sender->SetParameters(parameters);
  if (!result.ok()) throw std::runtime_error(result.message());
}

void Engine::set_sending(bool enabled) {
  if (microphone) (*microphone)->set_enabled(enabled);
}

void Engine::consume(rust::Str options_text, double volume) {
  if (!recv) throw std::runtime_error("No receive transport.");
  auto options = json::parse(to_string(options_text));
  auto producer_id = options.at("producerId").get<std::string>();
  close_consumer(producer_id);
  auto rtp_parameters = options.at("rtpParameters");
  auto consumer = recv->Consume(listener.get(), options.at("id").get<std::string>(), producer_id,
                                options.at("kind").get<std::string>(), &rtp_parameters);
  consumers[producer_id] = consumer;
  set_volume(producer_id, volume);
}

void Engine::close_consumer(rust::Str producer_id) {
  auto it = consumers.find(to_string(producer_id));
  if (it == consumers.end()) return;
  it->second->Close();
  delete it->second;
  consumers.erase(it);
}

void Engine::set_volume(rust::Str producer_id, double volume) {
  auto it = consumers.find(to_string(producer_id));
  if (it == consumers.end()) return;
  auto track = static_cast<webrtc::AudioTrackInterface*>(it->second->GetTrack());
  // Remote audio sources take a gain from 0 to 10.
  if (track && track->GetSource()) track->GetSource()->SetVolume(std::clamp(volume, 0.0, 10.0));
}

rust::String Engine::consumer_stats(rust::Str producer_id) const {
  auto it = consumers.find(to_string(producer_id));
  if (it == consumers.end()) throw std::runtime_error("No consumer.");
  return it->second->GetStats().dump();
}

rust::Vec<DeviceInfo> Engine::audio_devices(bool input) const {
  rust::Vec<DeviceInfo> devices;
  worker->BlockingCall([&] { list_devices(**adm, input, devices); });
  return devices;
}

void Engine::select_audio_device(bool input, int32_t index) {
  bool ok = worker->BlockingCall([&] {
    auto& module = **adm;
    if (input) {
      bool active = module.Recording();
      if (module.RecordingIsInitialized() && module.StopRecording() != 0) return false;
      return select_device(module, input, index, synthetic) &&
             (!active || (module.InitRecording() == 0 && module.StartRecording() == 0));
    }
    bool active = module.Playing();
    if (module.PlayoutIsInitialized() && module.StopPlayout() != 0) return false;
    return select_device(module, input, index, synthetic) &&
           (!active || (module.InitPlayout() == 0 && module.StartPlayout() == 0));
  });
  if (!ok) throw std::runtime_error("Couldn't select that audio device.");
}

void Engine::set_transmit_config(const TransmitConfig& config) const {
  gate->configure(config);
}

void Engine::set_talking(bool talking) const {
  gate->set_talking(talking);
}

TransmitState Engine::take_transmit_state() const {
  return gate->take_state();
}

float Engine::take_input_level() const {
  return meter->input.exchange(0, std::memory_order_relaxed);
}

float Engine::take_output_level() const {
  return meter->output.exchange(0, std::memory_order_relaxed);
}

std::unique_ptr<Engine> new_engine(rust::Box<Callbacks> callbacks, bool synthetic) {
  return std::make_unique<Engine>(std::move(callbacks), synthetic);
}

Monitor::Monitor(bool synthetic, const TransmitConfig& config, int32_t input, int32_t output)
    : gate(std::make_shared<VoiceGate>()) {
  gate->configure(config);
  transport = std::make_unique<MonitorTransport>(gate);
  adm = std::make_unique<webrtc::scoped_refptr<webrtc::AudioDeviceModule>>();
  worker = webrtc::Thread::Create();
  worker->SetName("korero-monitor", nullptr);
  if (!worker->Start()) throw std::runtime_error("Couldn't start the microphone preview.");
  std::string error;
  worker->BlockingCall([&] {
    auto module = create_device(synthetic);
    if (!module || module->Init() != 0) {
      error = "No audio device is available.";
      return;
    }
    *adm = module;
    module->RegisterAudioCallback(transport.get());
    if (!select_device(*module, true, input, synthetic) || module->InitRecording() != 0 ||
        module->StartRecording() != 0) {
      error = microphone_error(synthetic);
      return;
    }
    // Playback is best effort: the meter still works without it.
    if (select_device(*module, false, output, synthetic) && module->InitPlayout() == 0) module->StartPlayout();
  });
  if (!error.empty()) {
    shutdown();
    throw std::runtime_error(error);
  }
}

Monitor::~Monitor() {
  shutdown();
}

void Monitor::shutdown() {
  if (!worker) return;
  worker->BlockingCall([&] {
    if (adm && *adm) {
      auto& module = *adm;
      if (module->Recording()) module->StopRecording();
      if (module->Playing()) module->StopPlayout();
      module->RegisterAudioCallback(nullptr);
      module->Terminate();
      *adm = nullptr;
    }
  });
  worker->Stop();
  worker.reset();
}

void Monitor::set_transmit_config(const TransmitConfig& config) const {
  gate->configure(config);
}

void Monitor::set_talking(bool talking) const {
  gate->set_talking(talking);
}

TransmitState Monitor::take_transmit_state() const {
  return gate->take_state();
}

std::unique_ptr<Monitor> new_monitor(bool synthetic, const TransmitConfig& config, int32_t input, int32_t output) {
  return std::make_unique<Monitor>(synthetic, config, input, output);
}

rust::Vec<DeviceInfo> list_audio_devices(bool synthetic, bool input) {
  rust::Vec<DeviceInfo> devices;
  auto thread = webrtc::Thread::Create();
  if (!thread->Start()) return devices;
  thread->BlockingCall([&] {
    auto module = create_device(synthetic);
    if (!module || module->Init() != 0) return;
    list_devices(*module, input, devices);
    module->Terminate();
  });
  thread->Stop();
  return devices;
}

}  // namespace korero_media
