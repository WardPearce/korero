import { fail } from "../security/errors";

/** Shared by both upload routes. Bytes stay reserved through validation, decoding and storage. */
export class AttachmentUploads {
  private readonly activeAccounts = new Set<string>();
  private bufferedBytes = 0;

  constructor(private readonly maxConcurrent: number, private readonly maxBytes: () => number) {}

  async run<T>(accountId: string, upload: (reserve: (bytes: number) => void) => Promise<T>) {
    if (this.activeAccounts.has(accountId) || this.activeAccounts.size >= this.maxConcurrent) fail("RATE_LIMITED");
    this.activeAccounts.add(accountId);
    let reserved = 0;
    try {
      return await upload((bytes) => {
        if (this.bufferedBytes + bytes > this.maxBytes()) fail("RATE_LIMITED");
        this.bufferedBytes += bytes;
        reserved += bytes;
      });
    } finally {
      this.bufferedBytes -= reserved;
      this.activeAccounts.delete(accountId);
    }
  }
}
