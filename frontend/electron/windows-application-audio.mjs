import { createRequire } from "node:module";
import { basename } from "node:path";
import { setImmediate } from "node:timers/promises";
import { isMainThread, parentPort, workerData } from "node:worker_threads";

const require = createRequire(import.meta.url);

function audioBinding() {
  try {
    return require(`@studio-sadola/flexaudio-win32-${process.arch}-msvc`);
  } catch (cause) {
    throw new Error("Windows application audio is unavailable in this installation.", { cause });
  }
}

export async function windowsApplications(ownProcesses) {
  const processes = await audioBinding().processes();
  const ownPids = new Set([process.pid, process.ppid, ...ownProcesses()]);
  const ownExecutable = basename(process.execPath).toLowerCase();
  const external = processes.filter(({ pid, executable }) =>
    executable && executable.toLowerCase() !== ownExecutable && !ownPids.has(pid));
  const counts = new Map();
  for (const { name } of external) counts.set(name, (counts.get(name) ?? 0) + 1);
  return new Map(external.map(({ pid, name, executable }) => {
    const id = JSON.stringify([pid, executable.toLowerCase()]);
    return [id, { id, name: counts.get(name) > 1 ? `${name} (PID ${pid})` : name, inputs: [{ pid }] }];
  }));
}

if (!isMainThread) {
  // Native WASAPI activation can block. Keep it off the Electron main thread.
  const { openStream } = audioBinding();
  const streams = [];
  let stopping = false;
  const stop = async () => {
    if (stopping) return;
    stopping = true;
    await Promise.allSettled(streams.map((stream) => stream.stop()));
    parentPort.close();
  };
  parentPort.once("message", stop);
  try {
    for (const [index, pid] of workerData.entries()) {
      if (stopping) break;
      streams.push(openStream({
        kind: "process", processId: pid, mode: "include", outputRate: 48000, outputChannels: 2, ringCapacityChunks: 10,
      },
        ({ data, frames }) => {
          if (!frames) return;
          const pcm = Int16Array.from(data, (sample) => Math.max(-32768, Math.min(32767, sample * 32768)));
          parentPort.postMessage({ index, data: pcm.buffer }, [pcm.buffer]);
        },
        (event) => {
          if (event.type === "terminalError") parentPort.postMessage({ index });
        }));
      await setImmediate();
    }
    if (!stopping) parentPort.postMessage({ ready: true });
  } catch (error) {
    parentPort.postMessage({ error: error.message });
    await stop();
  }
}
