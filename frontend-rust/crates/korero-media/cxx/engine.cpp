#include "korero-media/cxx/engine.hpp"
#include "korero-media/src/ffi.rs.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <stdexcept>
#include <thread>
#include <vector>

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
            value = int16_t(0.3 * 32767 * std::sin(2 * M_PI * 440 * double(sample++) / kRate));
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
    : callbacks(std::move(callbacks_)), responses(std::make_shared<Responder>()) {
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
  adm = std::make_unique<webrtc::scoped_refptr<webrtc::AudioDeviceModule>>();
  // The audio device belongs to the worker thread.
  worker->BlockingCall([&] {
    webrtc::scoped_refptr<webrtc::AudioDeviceModule> base;
    if (use_synthetic) {
      auto device = webrtc::make_ref_counted<SyntheticAudioDevice>();
      synthetic = device.get();
      base = device;
    } else {
      base = webrtc::CreateAudioDeviceModule(webrtc::CreateEnvironment(), webrtc::AudioDeviceModule::kPlatformDefaultAudio);
    }
    if (base) *adm = webrtc::CreateAudioDeviceWithDataObserver(base, std::make_unique<LevelObserver>(meter.get()));
  });
  if (!*adm) throw std::runtime_error("No audio device is available.");

  factory = std::make_unique<webrtc::scoped_refptr<webrtc::PeerConnectionFactoryInterface>>(webrtc::CreatePeerConnectionFactory(
      network.get(), worker.get(), signaling.get(), *adm, webrtc::CreateBuiltinAudioEncoderFactory(),
      webrtc::CreateBuiltinAudioDecoderFactory(),
      std::make_unique<webrtc::VideoEncoderFactoryTemplate<webrtc::LibvpxVp8EncoderTemplateAdapter>>(),
      std::make_unique<webrtc::VideoDecoderFactoryTemplate<webrtc::LibvpxVp8DecoderTemplateAdapter>>(), nullptr, nullptr));
  if (!*factory) throw std::runtime_error("Couldn't create the WebRTC factory.");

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
  worker->BlockingCall([&] {
    auto& module = *adm;
    int16_t count = input ? module->RecordingDevices() : module->PlayoutDevices();
    for (int16_t i = 0; i < count; i++) {
      char name[webrtc::kAdmMaxDeviceNameSize] = {0};
      char guid[webrtc::kAdmMaxGuidSize] = {0};
      int32_t result = input ? module->RecordingDeviceName(i, name, guid) : module->PlayoutDeviceName(i, name, guid);
      if (result == 0) devices.push_back(DeviceInfo{rust::String::lossy(name), rust::String::lossy(guid)});
    }
  });
  return devices;
}

void Engine::select_audio_device(bool input, int32_t index) {
  bool ok = true;
  worker->BlockingCall([&] {
    auto& module = *adm;
    // On Linux and macOS index 0 is the system default.
    uint16_t device_index = index < 0 ? 0 : uint16_t(index);
    if (input) {
      bool active = module->Recording();
      if (active) module->StopRecording();
      ok = module->SetRecordingDevice(device_index) == 0;
      if (active && module->InitRecording() == 0) module->StartRecording();
    } else {
      bool active = module->Playing();
      if (active) module->StopPlayout();
      ok = module->SetPlayoutDevice(device_index) == 0;
      if (active && module->InitPlayout() == 0) module->StartPlayout();
    }
  });
  if (!ok) throw std::runtime_error("Couldn't select that audio device.");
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

}  // namespace korero_media
