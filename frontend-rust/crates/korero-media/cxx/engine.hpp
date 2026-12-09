// The C++ half of korero-media: one mediasoup Device with at most one send and one receive
// transport, on a PeerConnectionFactory whose threads and audio device this engine owns.
//
// Threading: every Engine method is called from the single Rust media thread. mediasoupclient
// blocks that thread inside Produce() and the first Consume() until the transport's connect and
// produce callbacks are answered, so those are answered through Responder, which any thread may
// use.

#pragma once

#include <atomic>
#include <cstdint>
#include <future>
#include <map>
#include <memory>
#include <mutex>
#include <string>

#include "rust/cxx.h"

namespace webrtc {
class AudioDeviceModule;
class AudioSourceInterface;
class AudioTrackInterface;
class PeerConnectionFactoryInterface;
class Thread;
template <typename T>
class scoped_refptr;
}  // namespace webrtc

namespace mediasoupclient {
class Consumer;
class Device;
class Producer;
class RecvTransport;
class SendTransport;
}  // namespace mediasoupclient

namespace korero_media {

struct Callbacks;  // Rust
struct AudioSettings;
struct DeviceInfo;
struct TransmitConfig;
struct TransmitState;
class Listener;
class RecvListener;
class LevelMeter;
class SyntheticAudioDevice;
class VoiceGate;
class MonitorTransport;

// Holds the promises mediasoupclient waits on, until Rust answers them.
class Responder {
 public:
  uint64_t add_connect(std::promise<void> promise);
  uint64_t add_produce(std::promise<std::string> promise);
  // An empty error means success.
  void resolve_connect(uint64_t request, rust::Str error) const;
  void resolve_produce(uint64_t request, rust::Str producer_id, rust::Str error) const;
  // Rejects every waiting request, so a blocked media thread can finish.
  void fail_all(rust::Str error) const;

 private:
  mutable std::mutex mutex;
  uint64_t next = 0;
  mutable std::map<uint64_t, std::promise<void>> connects;
  mutable std::map<uint64_t, std::promise<std::string>> produces;
};

class Engine {
 public:
  Engine(rust::Box<Callbacks> callbacks, bool synthetic);
  ~Engine();

  std::shared_ptr<Responder> responder() const;

  // Loads the router's RTP capabilities. Returns this device's receive capabilities (JSON).
  rust::String load(rust::Str router_rtp_capabilities);
  bool can_produce_audio() const;

  // `options` is the `media.transport.create` response. Replaces an existing transport.
  void create_transport(bool send, rust::Str options);
  void close_transport(bool send);
  rust::String transport_stats(bool send) const;
  void restart_ice(bool send, rust::Str ice_parameters);

  // Opens the microphone and sends it. Blocks until the server has created the producer.
  rust::String produce_audio(const AudioSettings& settings, uint32_t max_bitrate);
  void set_max_bitrate(uint32_t max_bitrate);
  // Gates the captured audio without renegotiating, for push-to-talk.
  void set_sending(bool enabled);
  // `options` is the `media.consumer.create` response.
  void consume(rust::Str options, double volume);
  void close_consumer(rust::Str producer_id);
  void set_volume(rust::Str producer_id, double volume);
  rust::String consumer_stats(rust::Str producer_id) const;

  rust::Vec<DeviceInfo> audio_devices(bool input) const;
  // Index into audio_devices(); -1 selects the system default.
  void select_audio_device(bool input, int32_t index);

  // Input level, input mode and noise gate for the microphone. Applies immediately.
  void set_transmit_config(const TransmitConfig& config) const;
  // The talk key for push-to-talk and toggle-to-talk.
  void set_talking(bool talking) const;
  // Whether the microphone is open and the user is speaking, and the raw microphone peak since
  // the last call.
  TransmitState take_transmit_state() const;

  // Peak of the sent microphone audio since the last call, 0..1.
  float take_input_level() const;
  // Peak of the mixed playback since the last call, 0..1.
  float take_output_level() const;

 private:
  void close_producer();

  rust::Box<Callbacks> callbacks;
  std::shared_ptr<Responder> responses;
  std::unique_ptr<webrtc::Thread> network;
  std::unique_ptr<webrtc::Thread> worker;
  std::unique_ptr<webrtc::Thread> signaling;
  std::unique_ptr<webrtc::scoped_refptr<webrtc::AudioDeviceModule>> adm;
  SyntheticAudioDevice* synthetic = nullptr;
  std::unique_ptr<webrtc::scoped_refptr<webrtc::PeerConnectionFactoryInterface>> factory;
  std::unique_ptr<mediasoupclient::Device> device;
  std::unique_ptr<Listener> listener;
  std::unique_ptr<RecvListener> recv_listener;
  mediasoupclient::SendTransport* send = nullptr;
  mediasoupclient::RecvTransport* recv = nullptr;
  mediasoupclient::Producer* producer = nullptr;
  std::unique_ptr<webrtc::scoped_refptr<webrtc::AudioTrackInterface>> microphone;
  std::unique_ptr<LevelMeter> meter;
  std::shared_ptr<VoiceGate> gate;
  std::map<std::string, mediasoupclient::Consumer*> consumers;
};

std::unique_ptr<Engine> new_engine(rust::Box<Callbacks> callbacks, bool synthetic);

// "Listen to microphone": plays the microphone back through the same input level, input mode
// and noise gate a call would use, without connecting anywhere. It opens its own audio device,
// so it works outside a call. Every method may be called from any thread.
class Monitor {
 public:
  // Device indexes are into list_audio_devices(); -1 is the system default.
  Monitor(bool synthetic, const TransmitConfig& config, int32_t input, int32_t output);
  ~Monitor();

  void set_transmit_config(const TransmitConfig& config) const;
  void set_talking(bool talking) const;
  TransmitState take_transmit_state() const;

 private:
  void shutdown();

  std::shared_ptr<VoiceGate> gate;
  std::unique_ptr<MonitorTransport> transport;
  std::unique_ptr<webrtc::Thread> worker;
  std::unique_ptr<webrtc::scoped_refptr<webrtc::AudioDeviceModule>> adm;
};

std::unique_ptr<Monitor> new_monitor(bool synthetic, const TransmitConfig& config, int32_t input, int32_t output);

// The audio devices, without an engine: opens the audio layer briefly to list them.
rust::Vec<DeviceInfo> list_audio_devices(bool synthetic, bool input);

}  // namespace korero_media
