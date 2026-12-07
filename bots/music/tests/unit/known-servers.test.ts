import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, describe, it } from "node:test";
import { CertificateChangedError, KnownServers } from "../../src/bot/known-servers.ts";

const pin = (letter: string) => `sha256/${letter.repeat(43)}=`;

describe("KnownServers (trust on first use)", () => {
  const directories: string[] = [];
  after(() => Promise.all(directories.map((path) => rm(path, { recursive: true, force: true }))));
  const directory = async () => { const path = await mkdtemp(join(tmpdir(), "kmb-known-")); directories.push(path); return join(path, "data"); };

  it("trusts a new server, remembers it owner-only, and accepts it again", async () => {
    const data = await directory();
    const known = new KnownServers(data);
    assert.equal(known.check("127.0.0.1:8443", pin("A")), "new");
    assert.equal(known.check("127.0.0.1:8443", pin("A")), "trusted");
    assert.equal((await stat(known.file)).mode & 0o777, 0o600);
    assert.deepEqual(JSON.parse(await readFile(known.file, "utf8")), { "127.0.0.1:8443": pin("A") });
    assert.equal(new KnownServers(data).check("127.0.0.1:8443", pin("A")), "trusted", "survives restarts");
  });

  it("refuses a changed key and reports it as unrecoverable", async () => {
    const data = await directory();
    new KnownServers(data).check("chat.example:8443", pin("A"));
    const known = new KnownServers(data);
    assert.equal(known.mismatch, undefined);
    assert.throws(() => known.check("chat.example:8443", pin("B")), CertificateChangedError);
    assert.match(known.mismatch!.message, /changed since the bot first trusted it/);
    assert.match(known.mismatch!.message, /known-servers\.json/);
    assert.deepEqual(JSON.parse(await readFile(known.file, "utf8")), { "chat.example:8443": pin("A") }, "the stored key is kept");
  });

  it("pins each server separately", async () => {
    const known = new KnownServers(await directory());
    assert.equal(known.check("a:8443", pin("A")), "new");
    assert.equal(known.check("b:8443", pin("B")), "new");
  });
});
