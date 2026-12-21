<script lang="ts" module>
  export interface CaptureSetup {
    /** The popout's body. An absent target opens setup in the main window. */
    target?: HTMLElement;
  }
</script>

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
  import { mobileApp, supportsApplicationAudio, supportsScreenSourceAudio } from "#lib/connection/platform";
  import { listApplicationAudio, mixApplicationAudio, type ApplicationAudioMix, type ApplicationAudioSetting, type ApplicationAudioSource } from "#lib/media/application-audio";
  import { ShareAudioOutput } from "#lib/media/share-audio";
  import { chooseScreen, ScreenMedia, supportsWebRtc, type ScreenSettings, type ScreenSubscription, type VideoSource } from "#lib/media/screen-media";
  import {
    defaultCameraCapture, defaultScreenCapture, getCapturePreferences, saveCapturePreferences, type CapturePreferences,
  } from "#lib/preferences";

  let { snapshot, visible, controlsTarget, inlineTarget, expandedTarget, callControlsTarget, callControlsDisabled = false,
    callPopupBody, source = "screen", setup = $bindable(), captureScreen }: {
    snapshot: Snapshot; visible: boolean; controlsTarget?: HTMLElement; inlineTarget?: HTMLElement;
    expandedTarget?: HTMLElement; callControlsTarget?: HTMLElement; callControlsDisabled?: boolean;
    callPopupBody?: HTMLElement; source?: VideoSource; setup?: CaptureSetup;
    captureScreen?: (audio: boolean, setup: CaptureSetup) => Promise<MediaStream>;
  } = $props();
  type AudioMode = "none" | "source" | "applications";
  interface Publication {
    id: string;
    title: string;
    capture: MediaStream;
    preview: MediaStream;
    settings: ScreenSettings;
    requestedAudio: boolean;
    applicationAudio?: ApplicationAudioMix;
    /** The gain stage viewers hear; absent when the share sends no audio. */
    output?: ShareAudioOutput;
    audioVolume: number;
    audioMuted: boolean;
    session?: ScreenMedia;
    readonly channel: string;
    producerId?: string;
    seen: boolean;
    starting: boolean;
    closing: boolean;
    editing: boolean;
    failure: string;
  }

  let publications = $state<Publication[]>([]);
  let setupForm = $state<HTMLFormElement>();
  let choosing = $state(false);
  let publishing = $state(false);
  let draft = $state<MediaStream>();
  let editing = $state<Publication>();
  let setupVersion = 0;
  let incoming: ScreenMedia | undefined;
  let incomingChannel: string | null = null;
  const watched = new SvelteMap<string, { subscription: ScreenSubscription; stream?: MediaStream }>();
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
  const setupOpen = $derived(Boolean(setup));
  const canShareSourceAudio = supportsScreenSourceAudio();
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
  const screenResolutions = $derived([{ value: "0", label: $_("screen.share.sourceResolution") }, ...cameraResolutions, { value: "1440", label: "1440p" }]);
  const frameRates = $derived([5, 15, 30, 60].map((fps) => ({ value: String(fps), label: $_("screen.share.fps", { fps }) })));
  const audioBitrates = [64, 96, 128, 192, 256, 320].map((bitrate) => ({ value: String(bitrate), label: String(bitrate) }));
  const canCapture = $derived(typeof navigator !== "undefined" &&
    typeof navigator.mediaDevices?.[camera ? "getUserMedia" : "getDisplayMedia"] === "function");
  const availableShares = $derived(camera ? snapshot.cameras : snapshot.screens);
  const cameraPublication = $derived(camera ? publications[0] : undefined);
  const viewerTarget = $derived(expandedTarget ?? inlineTarget);
  const viewerVisible = $derived(Boolean(expandedTarget) || visible);
  const member = $derived(snapshot.members.find(({ connectionId }) => connectionId === snapshot.connectionId));
  const canReceive = $derived(Boolean(snapshot.channelId) && !member?.deafened && !member?.adminDeafened && !member?.afk);
  const hasSharePermission = $derived((camera ? snapshot.canUseCamera ?? snapshot.canShareScreen : snapshot.canShareScreen) !== false);
  const canShare = $derived(hasSharePermission && canReceive && !member?.adminMuted);
  const canStartCapture = $derived(canCapture && Boolean(snapshot.channelId) && hasSharePermission && !(camera && mobileApp()));
  const captureLabel = $derived(camera ? $_(cameraPublication ? "screen.share.cameraOff" : "screen.share.cameraOn")
    : $_(publications.length ? "screen.share.another" : "screen.share.shareScreen"));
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
      audio: entry.output ? {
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

  $effect.pre(() => {
    if (setup?.target && setup.target !== callPopupBody) setup = undefined;
  });

  $effect(() => {
    const channel = snapshot.channelId;
    const live = availableShares ?? [];
    if (!canShare && !editing && setupOpen && !publishing) setup = undefined;
    for (const entry of publications) {
      if (entry.channel !== channel) {
        untrack(() => { void stopPublication(entry); });
        continue;
      }
      const present = live.some(({ producerId }) => producerId === entry.producerId);
      if (present) entry.seen = true;
      const ended = entry.seen && !present;
      if (!canShare) {
        entry.failure = "";
        if (entry.session) {
          if (camera) untrack(() => { void stopPublication(entry); });
          else untrack(() => { void closePublication(entry); });
        }
      } else if (entry.session && ended) {
        if (camera) untrack(() => { void stopPublication(entry); });
        else untrack(() => { void closePublication(entry); });
      }
      if (canShare && !entry.session && !entry.starting && !entry.closing && !entry.editing && !entry.failure) {
        untrack(() => { void publish(entry); });
      }
    }
  });

  $effect(() => {
    if (!canReceive || (incoming && incomingChannel !== snapshot.channelId)) {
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
    canMixApplications = !camera && supportsApplicationAudio();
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
    setup = undefined;
    clearDraft();
    for (const entry of publications) {
      stopCapture(entry.capture);
      entry.output?.stop();
      entry.applicationAudio?.stop();
      void entry.session?.close();
    }
    void incoming?.close();
  });

  function media(failed: (message: string) => void) {
    const e2ee = Boolean(snapshot.channels.find(({ id }) => id === snapshot.channelId)?.e2ee);
    return new ScreenMedia(snapshot.connectionId, snapshot.channelId!, failed, source, e2ee);
  }

  function stopCapture(stream?: MediaStream) {
    stream?.getTracks().forEach((track) => track.stop());
  }

  function clearDraft() {
    if (draft && draft !== editing?.capture && !publications.some((entry) => entry.capture === draft)) stopCapture(draft);
    draft = undefined;
    editing = undefined;
    audioApplications = [];
    availableApplications = [];
    applicationError = "";
    loadingApplications = false;
  }

  function openSetup(entry?: Publication, target?: HTMLElement) {
    if (setupOpen || publishing || entry?.starting || entry?.closing) return;
    if (!supportsWebRtc()) {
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
    sourceHasAudio = Boolean(draft?.getAudioTracks().some((track) => track.readyState === "live"));
    cameraDevice = (draft && trackDevice(draft)) || captureDefaults.deviceId || "";
    setup = { target };
    if (camera) void refreshCameras();
    if (audioMode === "applications") void refreshApplications();
  }

  function toggleCapture(event: MouseEvent & { currentTarget: HTMLElement }) {
    if (cameraPublication) void stopPublication(cameraPublication);
    else {
      const doc = event.currentTarget.ownerDocument;
      openSetup(undefined, doc === document ? undefined : doc.body);
    }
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
    if (editing?.output) setShareAudio(editing, volume, false);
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
    if (editing === entry) audioVolume = volume;
  }

  function rememberAudioVolume(volume: number) {
    captureDefaults = { ...captureDefaults, audioVolume: volume };
    void saveCapturePreferences(source, captureDefaults).catch(() => {});
  }

  function trackDevice(stream: MediaStream) {
    return stream.getVideoTracks()[0]?.getSettings().deviceId ?? "";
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
    const request = setup;
    if (!request || choosing || publishing || (!canShare && !editing)) return;
    choosing = true;
    setupError = "";
    // Always ask for audio so switching audio modes later never means choosing the source again.
    const audio = !camera && canShareSourceAudio;
    try {
      const device = cameraDevice;
      const stream = camera ? await openCamera(device).catch((failure) => {
        // A remembered camera may have been unplugged; fall back to the default one.
        if (device && failure instanceof DOMException && ["NotFoundError", "OverconstrainedError"].includes(failure.name)) return openCamera("");
        throw failure;
      }) : await (captureScreen ? captureScreen(audio, request) : chooseScreen(audio));
      if (destroyed || setup !== request || (!canShare && !editing)) {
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
      sourceHasAudio = stream.getAudioTracks().length > 0;
      stream.getVideoTracks()[0]?.addEventListener("ended", () => {
        if (draft === stream && !publications.some((entry) => entry.capture === stream)) {
          stopCapture(stream);
          draft = undefined;
        }
      }, { once: true });
    } catch (failure) {
      if (setup === request && (camera || !(failure instanceof DOMException && failure.name === "NotAllowedError"))) setupError = messageFrom(failure);
    } finally {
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
        : mix?.track ?? stream.getAudioTracks().find((track) => track.readyState === "live");
      const muted = Boolean(entryBeingEdited?.audioMuted);
      if (input) output = new ShareAudioOutput(input, volume, muted);
      if (entryBeingEdited) {
        mixInUse = await editPublication(entryBeingEdited, stream, settings, mix, output, volume, muted);
      } else {
        let number = 1;
        while (publications.some(({ id }) => id === `local-${number}`)) number++;
        publications.push({
          id: `local-${number}`, title: number === 1 ? $_("screen.share.yourScreen") : $_("screen.share.yourScreenNumbered", { number }),
          channel, capture: stream, preview: new MediaStream(stream.getVideoTracks()), settings, requestedAudio,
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
      setup = undefined;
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

  function watchCapture(entry: Publication, stream: MediaStream) {
    stream.getVideoTracks()[0]?.addEventListener("ended", () => {
      if (entry.capture === stream && publications.includes(entry)) void stopPublication(entry);
    }, { once: true });
  }

  function outgoingCapture(stream: MediaStream, output?: ShareAudioOutput) {
    return new MediaStream([...stream.getVideoTracks(), ...(output ? [output.track] : [])]);
  }

  async function editPublication(entry: Publication, stream: MediaStream, settings: ScreenSettings,
    mix: ApplicationAudioMix | undefined, output: ShareAudioOutput | undefined, volume: number, muted: boolean) {
    const previous = entry.capture;
    const session = entry.session;
    entry.editing = true;
    try {
      if (session && entry.producerId) {
        try {
          await session.updateShare(outgoingCapture(stream, output), settings);
        } catch (failure) {
          if (entry.session === session) {
            try {
              await session.updateShare(outgoingCapture(previous, entry.output), entry.settings);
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
        for (const track of entry.preview.getTracks()) entry.preview.removeTrack(track);
        for (const track of stream.getVideoTracks()) entry.preview.addTrack(track);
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
    if (channel !== snapshot.channelId || destroyed || !canShare || entry.session || entry.starting || entry.closing) return;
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
    try {
      const id = await session.share(outgoingCapture(entry.capture, entry.output), entry.settings);
      if (entry.session === session && snapshot.channelId === channel) entry.producerId = id;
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
    if (editing === entry) setup = undefined;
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

  function showPreview(element: HTMLVideoElement, stream: MediaStream) {
    element.srcObject = stream;
    return () => { element.srcObject = null; };
  }
</script>

{#if camera}
  {#if viewerVisible && (shares.length || cameraPublication?.producerId || cameraWatch || error)}
    <Portal to={viewerTarget} disabled={!viewerTarget}>
      <section class={["camera-sharing", { expanded: expandedTarget }]} aria-label={$_("screen.share.cameraVideo")}>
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
          {@const stream = cameraWatch?.stream ?? cameraPublication!.capture}
          <video autoplay muted playsinline aria-label={cameraWatch?.stream ? $_("screen.share.sharedCamera") : $_("screen.share.cameraPreview")}
            {@attach (element) => showPreview(element, stream)}></video>
        {:else if cameraWatch}
          <p role="status">{$_("screen.share.openingCamera")}</p>
        {/if}
        {#if error}<p class="form-error" role="alert">{error}</p>{/if}
      </section>
    </Portal>
  {/if}
{:else}
  <ScreenShareViewer entries={screenEntries} own={ownScreens} inlineTarget={viewerTarget}
    visible={viewerVisible} expanded={Boolean(expandedTarget)} {error} />
{/if}

{#snippet captureButton(iconOnly: boolean)}
  <Tooltip text={captureLabel}>{#snippet child({ props })}
    <Button {...props} variant={cameraPublication ? "secondary" : "outline"} size={iconOnly ? "icon" : "default"}
      aria-label={iconOnly ? captureLabel : undefined} aria-pressed={camera ? Boolean(cameraPublication) : undefined}
      onclick={toggleCapture} disabled={(iconOnly && callControlsDisabled) || (!cameraPublication && (!canShare || publishing))}>
      {#if cameraPublication}<StopIcon size={16} aria-hidden="true" />{:else}<CaptureIcon size={16} aria-hidden="true" />{/if}
      {#if !iconOnly}{camera ? $_("screen.share.camera") : publications.length ? $_("screen.share.another") : $_("screen.share.screenshare")}{/if}
    </Button>
  {/snippet}</Tooltip>
{/snippet}

{#if cameraPublication || (visible && canStartCapture)}
  <Portal to={controlsTarget ?? "body"}>
    <div class={[controlsTarget ? "contents" : "share-controls-fallback", camera && !cameraPublication && "mobile-hidden"]}>
      {@render captureButton(false)}
    </div>
  </Portal>
{/if}
{#if callControlsTarget && (cameraPublication || canStartCapture)}
  <Portal to={callControlsTarget}>
    <BitsConfig defaultPortalTo={callControlsTarget.ownerDocument.body}>
      {@render captureButton(true)}
    </BitsConfig>
  </Portal>
{/if}

<Modal bind:open={() => setupOpen, (open) => { if (!open) setup = undefined; }} target={setup?.target}
    {title} description={camera ? $_("screen.share.cameraDescription")
    : editing ? $_("screen.share.editDescription") : $_("screen.share.description")}
    dismissible={!publishing}>
    <form class="dialog-form" bind:this={setupForm} onsubmit={submitShare}>
      {#if draft}
        <video autoplay muted playsinline aria-label={$_("screen.share.sourcePreview")} {@attach (element) => showPreview(element, draft!)}></video>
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
        <Button type="button" variant="outline" onclick={() => { setup = undefined; }} disabled={publishing}>{$_("common.cancel")}</Button>
        <Button type="submit" variant="default" disabled={!draft || choosing || publishing || (sourceAudio && !requestedAudio) ||
          (audioMode === "applications" && (!audioApplications.length || loadingApplications || Boolean(applicationError)))}>
          {publishing ? (editing ? $_("common.saving") : $_("screen.share.starting")) : editing ? $_("common.saveChanges") : camera ? $_("screen.share.startCamera") : $_("screen.share.goLive")}
        </Button>
      </div>
    </form>
</Modal>

<style>
  .camera-sharing { border-bottom: 1px solid var(--border); }
  .camera-sharing.expanded { order: -1; flex: none; max-height: 48%; overflow: auto; }
  .camera-sharing.expanded video { max-height: 24dvh; }
  .camera-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .camera-actions, .camera-sharing p { padding: 8px var(--ui-gap); }
  .share-controls-fallback { position: fixed; z-index: 41; top: 12px; right: 12px; display: flex; gap: 6px; }
  @media (max-width: 760px) { .mobile-hidden { display: none; } }
  video {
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
