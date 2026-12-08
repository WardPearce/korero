// Definitions the prebuilt libwebrtc (crow-misia/libwebrtc-bin 140.7339.2.0) declares in its
// headers but doesn't contain.

#include <api/field_trials.h>
#include <call/rtp_config.h>
#include <modules/congestion_controller/goog_cc/loss_based_bwe_v2.h>
#include <rtc_base/checks.h>

namespace webrtc {

// The package's patched headers add these constructors. Both structs initialize every member in
// the declaration, so the defaulted constructor is the intended definition.
RtpStreamConfig::Rtx::Rtx() = default;
LossBasedBweV2::Config::Config() = default;

// api/field_trials.cc isn't in the archive. Only libmediasoupclient's fallback for a missing
// PeerConnectionFactory calls this, and the native client always supplies its own factory.
absl_nullable std::unique_ptr<FieldTrials> FieldTrials::Create(absl::string_view) {
  RTC_CHECK(false) << "FieldTrials::Create is unavailable in this libwebrtc build";
  return nullptr;
}

}  // namespace webrtc
