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
class Listener;
class RecvListener;
class LevelMeter;
class SyntheticAudioDevice;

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
  std::map<std::string, mediasoupclient::Consumer*> consumers;
};

std::unique_ptr<Engine> new_engine(rust::Box<Callbacks> callbacks, bool synthetic);

}  // namespace korero_media
