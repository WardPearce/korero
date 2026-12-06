/**
 * Who may control playback. Anyone who can chat in the command channel may use read-only commands;
 * changing playback needs an allow-listed account ID, unless the operator opted in to letting everyone.
 */
export class Authorizer {
  private readonly allowed: ReadonlySet<string>;
  private readonly everyone: boolean;

  constructor(allowed: ReadonlySet<string>, everyone: boolean) {
    this.allowed = new Set([...allowed].map((id) => id.toLowerCase()));
    this.everyone = everyone;
  }

  canControl(accountId: string) {
    return this.everyone || this.allowed.has(accountId.toLowerCase());
  }

  /** A note for the operator's startup log. */
  describe() {
    if (this.everyone) return "every member who can chat in the command channel may control playback (BOT_ALLOW_EVERYONE=true)";
    if (!this.allowed.size) return "no one may control playback yet: set BOT_ALLOWED_ACCOUNT_IDS (use !whoami to find IDs) or BOT_ALLOW_EVERYONE=true";
    return `${this.allowed.size} allow-listed account(s) may control playback`;
  }
}
