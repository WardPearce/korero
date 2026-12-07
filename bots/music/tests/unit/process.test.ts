import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { ProcessError, run, spawnStream, terminate } from "../../src/utils/process.ts";

const node = process.execPath;

describe("run", () => {
  it("passes arguments without a shell", async () => {
    const result = await run(node, ["-e", "console.log(JSON.stringify(process.argv.slice(1)))", "; echo pwned", "$(id)"]);
    assert.equal(result.code, 0);
    assert.deepEqual(JSON.parse(result.stdout), ["; echo pwned", "$(id)"]);
  });

  it("captures exit codes and redacts stderr", async () => {
    const result = await run(node, ["-e", "console.error('fail https://x.googlevideo.com/v?sig=abc'); process.exit(3)"]);
    assert.equal(result.code, 3);
    assert.doesNotMatch(result.stderr, /sig=abc/);
  });

  it("keeps only the tail of noisy stderr", async () => {
    const result = await run(node, ["-e", "process.stderr.write('x'.repeat(100000) + 'END')"]);
    assert.ok(result.stderr.length <= 8192);
    assert.ok(result.stderr.endsWith("END"));
  });

  it("kills a process that runs past its timeout, including its children", async () => {
    const started = Date.now();
    await assert.rejects(run(node, ["-e", "require('child_process').spawn(process.execPath, ['-e', 'setInterval(()=>{},1000)'], {stdio:'inherit'}); setInterval(() => {}, 1000)"],
      { timeoutMs: 300 }), (error: ProcessError) => error.reason === "timeout");
    assert.ok(Date.now() - started < 4000);
  });

  it("can be cancelled", async () => {
    const controller = new AbortController();
    const pending = run(node, ["-e", "setInterval(() => {}, 1000)"], { signal: controller.signal });
    setTimeout(() => controller.abort(), 100);
    await assert.rejects(pending, (error: ProcessError) => error.reason === "aborted");
  });

  it("stops reading oversized output", async () => {
    await assert.rejects(run(node, ["-e", "process.stdout.write('x'.repeat(200000))"], { maxStdoutBytes: 1000 }),
      (error: ProcessError) => error.reason === "output");
  });

  it("reports a missing executable", async () => {
    await assert.rejects(run("definitely-not-a-real-binary-kmb", []), /not installed or not on PATH/);
  });
});

describe("spawnStream and terminate", () => {
  it("pipes one process into another and terminates both", async () => {
    const source = spawnStream(node, ["-e", "setInterval(() => process.stdout.write('abc'), 10)"]);
    const sink = spawnStream("cat", [], source.child.stdout!);
    const received = await new Promise<string>((done) => sink.child.stdout!.once("data", (chunk: Buffer) => done(chunk.toString())));
    assert.match(received, /abc/);
    await Promise.all([terminate(source.child), terminate(sink.child)]);
    assert.ok(source.child.signalCode === "SIGTERM" || source.child.exitCode !== null);
  });

  it("escalates to SIGKILL when SIGTERM is ignored", async () => {
    const stubborn = spawnStream(node, ["-e", "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)"]);
    await new Promise((done) => setTimeout(done, 200));
    await terminate(stubborn.child, 200);
    assert.equal(stubborn.child.signalCode, "SIGKILL");
  });
});
