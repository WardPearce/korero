import { forgetPasswordsOnServer } from "../preferences";
import { forgetPassword, getLocalBookmarkPasswords, getSavedPassword, preferences, type SavedServer } from "#lib/preferences";
import { applyAppearance, readAppearance, saveAppearance, type Appearance } from "#lib/theme";
import { t } from "#lib/i18n";
import { HostedAccount, type AccountPreferences, type BookmarkPassword } from "./hosted-account";
import { readLocalIdentity, type LocalProfile } from "./local-identity";

type HostedSession = Awaited<ReturnType<typeof HostedAccount.open>>;

/**
 * The signed-in profile's saved servers, server passwords and appearance. A hosted account keeps
 * them on its provider; a local identity keeps them on this device.
 */
export class AccountProfile {
  savedServers = $state.raw<SavedServer[]>([]);
  hostedAccount = $state.raw<HostedAccount>();
  /** The appearance in use: the account's when signed in to one, otherwise this device's. */
  appearance = $state.raw<Appearance>(readAppearance());
  private deviceAppearance = this.appearance;
  private bookmarkPasswords: BookmarkPassword[] = [];
  private pending = Promise.resolve();

  useLocal(profile: LocalProfile) {
    this.savedServers = profile.servers;
  }

  useHosted({ account, data }: HostedSession) {
    this.hostedAccount = account;
    this.apply(data);
  }

  /** Forgets the hosted account and returns to this device's appearance. */
  clear() {
    this.savedServers = [];
    this.bookmarkPasswords = [];
    this.hostedAccount = undefined;
    this.appearance = this.deviceAppearance;
    applyAppearance(this.appearance);
  }

  /** Moves passwords saved on this device by older versions into a restored hosted account. */
  async migrateLegacyPasswords({ account, data }: HostedSession) {
    const legacy = data.serverPasswords === undefined ? await getLocalBookmarkPasswords(data.servers).catch(() => []) : [];
    try {
      await this.update(account, (current) => {
        if (!legacy.length || current.serverPasswords !== undefined) return current;
        const origins = new Set(current.servers.map(({ origin }) => origin));
        return { ...current, serverPasswords: legacy.filter(({ origin }) => origins.has(origin)) };
      });
    } catch {
      if (this.hostedAccount === account && data.serverPasswords === undefined) this.bookmarkPasswords = legacy;
    }
  }

  /** Opens a hosted account on `provider`, bringing the local identity along when there is no account yet. */
  async transfer(provider: string, name: string, password: string) {
    await this.pending;
    if (this.hostedAccount) return this.hostedAccount.transfer(provider, name, password);
    const profile = await readLocalIdentity();
    if (!profile) throw new Error(t("app.localIdentityUnavailable"));
    return HostedAccount.open(provider, name, password, {
      privateKey: async () => profile.identity.privateKey,
      servers: profile.servers,
      serverPasswords: await getLocalBookmarkPasswords(profile.servers),
      appearance: this.deviceAppearance,
    });
  }

  /** Pulls the hosted account's preferences again, for changes made on another device. */
  refresh() {
    const account = this.hostedAccount;
    if (account) void this.update(account, (data) => data).catch(() => {});
  }

  async updateAppearance(edit: (appearance: Appearance) => Appearance) {
    const account = this.hostedAccount;
    if (account) {
      await this.update(account, (data) => ({ ...data, appearance: edit(data.appearance ?? this.deviceAppearance) }));
      return true;
    }
    this.deviceAppearance = edit(this.deviceAppearance);
    this.appearance = this.deviceAppearance;
    return saveAppearance(this.appearance);
  }

  /** Edits the saved servers, optionally storing a password for one of them. */
  updateSavedServers(edit: (servers: SavedServer[]) => SavedServer[], password?: BookmarkPassword) {
    const account = this.hostedAccount;
    if (account) return this.update(account, (data) => {
      const servers = edit(data.servers);
      const origins = new Set(servers.map(({ origin }) => origin));
      const serverPasswords = data.serverPasswords?.filter(({ origin }) => origins.has(origin) && origin !== password?.origin);
      if (password) return { ...data, servers, serverPasswords: [...serverPasswords ?? [], password] };
      return { ...data, servers, serverPasswords };
    });
    return this.queue(async () => {
      if (this.hostedAccount) return;
      const servers = await preferences.transaction("rw", preferences.servers, async () => {
        const previous = await preferences.servers.toArray();
        const entries = edit(previous);
        const origins = new Set(entries.map(({ origin }) => origin));
        await preferences.servers.bulkDelete(previous.filter(({ origin }) => !origins.has(origin)).map(({ origin }) => origin));
        await preferences.servers.bulkPut(entries);
        return entries;
      });
      if (!this.hostedAccount) this.savedServers = servers;
    });
  }

  async bookmarkPassword(origin: string, serverId: string) {
    if (this.hostedAccount) return this.bookmarkPasswords.find((entry) => entry.origin === origin && entry.serverId === serverId)?.password;
    return getSavedPassword(origin, serverId).catch(() => undefined);
  }

  /** Drops a saved password the server rejected. */
  forgetBookmarkPassword(origin: string, serverId: string, password: string) {
    const account = this.hostedAccount;
    const forget = account ? this.update(account, (data) => ({
      ...data,
      serverPasswords: data.serverPasswords?.filter((entry) =>
        entry.origin !== origin || entry.serverId !== serverId || entry.password !== password),
    })) : forgetPassword(origin, serverId, "", password);
    void forget.catch(() => {});
  }

  /** Removes passwords stored on this device for `origin`. A hosted account drops them along with the server. */
  async forgetServerPasswords(origin: string) {
    if (!this.hostedAccount) await forgetPasswordsOnServer(origin);
  }

  private apply(data: AccountPreferences) {
    this.savedServers = data.servers;
    this.bookmarkPasswords = data.serverPasswords ?? [];
    const next = data.appearance ?? this.deviceAppearance;
    if (JSON.stringify(this.appearance) !== JSON.stringify(next)) {
      this.appearance = next;
      applyAppearance(next);
    }
  }

  private queue(work: () => Promise<void>) {
    const next = this.pending.then(work);
    this.pending = next.catch(() => {});
    return next;
  }

  private update(account: HostedAccount, edit: (data: AccountPreferences) => AccountPreferences) {
    return this.queue(async () => {
      if (this.hostedAccount !== account) return;
      const data = await account.updatePreferences(edit);
      if (this.hostedAccount === account) this.apply(data);
    });
  }
}
