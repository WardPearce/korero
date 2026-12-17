import { apiFor, desktopApp, messageFrom, requestError, type ServerInfo } from "#lib/connection/client";
import { browserServerOrigin, browserSessions } from "#lib/connection/browser-session";
import { mobileApp } from "#lib/connection/platform";
import { certificateApproval, inspectServer, trustServer, type CertificateContact } from "#lib/connection/server-trust";
import { authenticateIdentity, identityError } from "#lib/identity/identity";
import type { AccountProfile } from "#lib/identity/account-profile.svelte";
import { preferences, savePassword, type SavedServer } from "#lib/preferences";
import { t } from "#lib/i18n";

export type ServerTarget = { origin: string; info: ServerInfo };

export const deviceName = desktopApp() ? "Korero.chat Desktop" : mobileApp() ? "Korero.chat Mobile" : "Korero.chat Web";

export async function fetchServerInfo(origin: string): Promise<ServerInfo> {
  const result = await apiFor(origin).server.info.get();
  if (result.error) throw requestError(result.error);
  if (!result.data || !("serverId" in result.data)) throw new Error(t("app.noServerDetails"));
  return result.data;
}

export interface ConnectFlowHost {
  readonly profile: AccountProfile;
  /** The display name a new account on the server starts with. */
  readonly username: string;
  /** True when the server already has a working connection, so it is shown instead of signed in again. */
  isLive(origin: string): boolean;
  /** Makes a server the one shown in the workspace. */
  focus(origin: string): void;
  /** Opens the channel list, once a server is connected. */
  showChannels(): void;
  beginSession(origin: string, info: ServerInfo): Promise<void>;
  reportError(message: string): void;
}

/**
 * The interactive connect dialog: finds a server by address or invitation link, confirms its
 * certificate, then signs in, registers or claims ownership, prompting for whatever it needs.
 */
export class ConnectFlow {
  open = $state(false);
  busy = $state(false);
  /** Whether registration is solving the server's proof-of-work check. */
  verifying = $state(false);
  error = $state("");
  /** The saved server being reconnected, so the rail can show it connecting. */
  bookmarkOrigin = $state("");
  address = $state(import.meta.env.VITE_DEFAULT_SERVER || "");
  trustPrompt = $state<(CertificateContact & { previous?: string }) | null>(null);
  discovery = $state.raw<ServerTarget | null>(null);
  accessPrompt = $state(false);
  invitationRequired = $state(false);
  setupToken = $state("");
  serverCode = $state("");
  serverPassword = $state("");
  remembered = $state(true);
  private savedServerPassword = $state<string>();
  readonly acceptsSetupToken = $derived(Boolean(this.discovery?.info.setupRequired || this.discovery?.info.ownerRecovery));
  readonly claimOwnership = $derived(this.acceptsSetupToken && Boolean(this.setupToken.trim()));
  readonly needsPassword = $derived(Boolean(this.discovery?.info.passwordRequired && !this.savedServerPassword &&
    (this.claimOwnership || !this.discovery.info.invitationPasswordBypass || !this.serverCode.trim())));

  constructor(private readonly host: ConnectFlowHost) {}

  reset(address = this.address) {
    this.address = address;
    this.discovery = null;
    this.trustPrompt = null;
    this.error = "";
    this.accessPrompt = false;
    this.invitationRequired = false;
    this.setupToken = "";
    this.serverCode = "";
    this.serverPassword = "";
    this.savedServerPassword = undefined;
    this.remembered = true;
    this.bookmarkOrigin = "";
  }

  show(address = "") {
    this.reset(address);
    this.open = true;
  }

  /** Reconnects a saved server that could not sign in by itself. */
  selectBookmark(origin: string) {
    this.reset(origin);
    this.bookmarkOrigin = origin;
    void this.discover();
  }

  readonly submitAddress = (event: SubmitEvent) => {
    event.preventDefault();
    void this.discover();
  };

  readonly approveTrust = async () => {
    if (!this.trustPrompt || this.busy) return;
    const contact = this.trustPrompt;
    this.trustPrompt = null;
    await this.attempt(() => this.loadServer(contact, contact.fingerprint, true), true);
  };

  readonly submitCode = async (event: SubmitEvent) => {
    event.preventDefault();
    const discovery = this.discovery;
    if (!discovery || this.busy) return;
    await this.attempt(() => this.claimOwnership ? this.enroll(discovery) : this.signIn(discovery));
  };

  private async attempt(work: () => Promise<void>, reveal = false) {
    this.busy = true;
    this.error = "";
    try {
      await work();
    } catch (error) {
      this.error = messageFrom(error);
      if (reveal) this.open = true;
    } finally {
      this.busy = false;
    }
  }

  private async discover() {
    if (this.busy) return;
    await this.attempt(async () => {
      const [address, invitation, ...extra] = this.address.trim().split("#");
      if (extra.length || (invitation !== undefined && !/^[A-Za-z0-9_-]{43}$/.test(invitation))) {
        throw new Error(t("app.fullInvitation"));
      }
      this.serverCode = invitation ?? "";
      if (!certificateApproval()) {
        const origin = browserServerOrigin(address);
        if (this.focusLive(origin)) return;
        await browserSessions.select(origin);
        await this.discoverServerInfo(origin);
        return;
      }
      const contact = await inspectServer(address);
      if (this.focusLive(contact.origin)) return;
      const previous = (await preferences.trust.get(contact.origin))?.fingerprint;
      if (previous && (previous === contact.fingerprint || previous === contact.legacyFingerprint)) {
        await this.loadServer(contact, previous, previous !== contact.fingerprint);
      }
      else if (!previous && contact.publiclyTrusted) await this.loadServer(contact, null);
      else {
        this.trustPrompt = { ...contact, previous };
        this.open = true;
      }
    }, true);
  }

  /** Entering the address of a server that is already connected shows it. */
  private focusLive(origin: string) {
    if (!this.host.isLive(origin)) return false;
    this.host.focus(origin);
    this.open = false;
    this.host.showChannels();
    return true;
  }

  private async loadServer(contact: CertificateContact, fingerprint: string | null, rememberTrust = false) {
    const origin = await trustServer(contact.origin, fingerprint);
    await browserSessions.select(origin);
    if (rememberTrust) await preferences.trust.put({ origin, fingerprint: contact.fingerprint });
    await this.discoverServerInfo(origin);
  }

  private async discoverServerInfo(origin: string) {
    const target = { origin, info: await fetchServerInfo(origin) };
    this.discovery = target;
    if (!target.info.identityAuthentication || !target.info.identityEnrollment) {
      throw new Error(t("app.updateServer"));
    }
    if (target.info.passwordRequired) {
      this.savedServerPassword = await this.host.profile.bookmarkPassword(origin, target.info.serverId);
    }
    if (target.info.setupRequired) {
      this.promptAccess();
      return;
    }
    await this.signIn(target);
  }

  private promptAccess() {
    this.accessPrompt = true;
    this.open = true;
  }

  private promptServerPassword(target: ServerTarget, rejectedPassword?: string) {
    if (rejectedPassword && rejectedPassword === this.savedServerPassword) {
      this.savedServerPassword = undefined;
      this.host.profile.forgetBookmarkPassword(target.origin, target.info.serverId, rejectedPassword);
    }
    this.promptAccess();
  }

  private async login(target: ServerTarget) {
    const password = target.info.passwordRequired ? this.serverPassword || this.savedServerPassword : undefined;
    const login = await authenticateIdentity(target.origin, target.info.serverId, deviceName, { operation: "login", password });
    if (login.status === 200) await this.finish(target, password);
    else if (login.status === 401 && target.info.passwordRequired) {
      this.serverCode = "";
      this.invitationRequired = false;
      this.promptServerPassword(target, password);
      if (!password) throw new Error(t("app.enterPassword"));
      throw identityError(login);
    }
    return login;
  }

  private async signIn(target: ServerTarget) {
    const login = await this.login(target);
    if (login.status === 200) return;
    if (login.status !== 404) throw identityError(login);
    // An unknown identity during owner recovery may be the Owner's replacement device, so offer the setup token field first.
    if (target.info.ownerRecovery && !this.accessPrompt) {
      this.promptAccess();
      return;
    }
    if (target.info.registration === "disabled") {
      throw new Error(t("app.registrationClosed"));
    }
    const needsInvitation = target.info.registration !== "open" && !this.serverCode.trim();
    if (needsInvitation || (this.needsPassword && !this.serverPassword)) {
      this.invitationRequired ||= needsInvitation;
      this.promptAccess();
      return;
    }
    await this.enroll(target);
  }

  private async enroll(target: ServerTarget) {
    const code = this.serverCode.trim();
    const bootstrap = this.claimOwnership;
    const password = target.info.passwordRequired && (bootstrap || !code || !target.info.invitationPasswordBypass)
      ? this.serverPassword || this.savedServerPassword : undefined;
    if (!bootstrap && target.info.registration === "disabled") {
      throw new Error(t("app.registrationClosed"));
    }
    const displayName = this.host.username;
    const result = await authenticateIdentity(target.origin, target.info.serverId, deviceName,
      bootstrap
        ? { operation: "bootstrap", displayName, token: this.setupToken.trim(), password }
        : { operation: "register", displayName, invitation: code || undefined, password },
      (state) => { this.verifying = state === "solving"; })
      .finally(() => { this.verifying = false; });
    if (bootstrap && result.status === 404) {
      // A recovery token that expired or was already used must not fall through to joining as a member.
      if (target.info.ownerRecovery) {
        this.setupToken = "";
        throw new Error(t("app.setupTokenUnavailable"));
      }
      const info = await fetchServerInfo(target.origin).catch(() => undefined);
      if (info && !info.setupRequired) {
        const updated = { ...target, info };
        this.setupToken = "";
        this.discovery = updated;
        await this.signIn(updated);
        return;
      }
    }
    if (!bootstrap && result.status === 409) {
      const login = await this.login(target);
      if (login.status === 200) return;
    }
    if (bootstrap && result.status === 401 && target.info.passwordRequired) {
      this.promptServerPassword(target, password);
      throw new Error(t("app.checkSetupToken"));
    }
    if (!bootstrap && result.status === 401) {
      if (code && !this.needsPassword) throw new Error(t("app.invitationInvalid"));
      if (!code && target.info.passwordRequired) this.promptServerPassword(target, password);
    }
    if (result.status !== 201) throw identityError(result);
    const account = result.body;
    if (!account || typeof account !== "object" || !("account" in account)) {
      throw new Error(t("app.noAccount"));
    }
    if (bootstrap) {
      target = { ...target, info: { ...target.info, setupRequired: false, ownerRecovery: false } };
      this.discovery = target;
      this.setupToken = "";
    }
    await this.finish(target, password);
  }

  private async finish(target: ServerTarget, password?: string) {
    const { profile } = this.host;
    this.host.focus(target.origin);
    try {
      await this.host.beginSession(target.origin, target.info);
    } catch (error) {
      this.host.reportError(messageFrom(error));
    }
    if (!profile.hostedAccount && password && password !== this.savedServerPassword) {
      await savePassword(target.origin, target.info.serverId, password).catch(() => {
        this.host.reportError(t("app.passwordSaveError"));
      });
    }
    if (this.remembered) {
      const previous = profile.savedServers.find(({ origin }) => origin === target.origin);
      const entry: SavedServer = { name: target.info.name, origin: target.origin, passwordRequired: target.info.passwordRequired };
      if (previous?.autoConnect === false) entry.autoConnect = false;
      const credential = password && password !== this.savedServerPassword
        ? { origin: entry.origin, serverId: target.info.serverId, password }
        : undefined;
      try {
        await profile.updateSavedServers((servers) => [entry, ...servers.filter(({ origin }) => origin !== entry.origin)], credential);
      } catch (error) { this.host.reportError(messageFrom(error)); }
    }
    this.open = false;
    this.host.showChannels();
    this.error = "";
    this.address = target.origin;
    this.serverCode = "";
    this.setupToken = "";
    this.serverPassword = "";
    this.savedServerPassword = undefined;
  }
}
