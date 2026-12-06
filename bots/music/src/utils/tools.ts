import type { Config } from "../config.ts";
import { errorMessage, type Logger } from "./logger.ts";
import { run } from "./process.ts";

/** Logs the versions of the external tools, warning about any that are missing. Missing tools are not fatal: chat still works. */
export async function checkTools(tools: Config["tools"], logger: Logger) {
  const probes: [string, string, string[]][] = [
    ["yt-dlp", tools.ytDlp, ["--version"]],
    ["deno", tools.deno, ["--version"]],
    ["ffmpeg", tools.ffmpeg, ["-hide_banner", "-version"]],
    ["ffprobe", tools.ffprobe, ["-hide_banner", "-version"]],
  ];
  await Promise.all(probes.map(async ([name, command, args]) => {
    try {
      const result = await run(command, args, { timeoutMs: 15_000 });
      const version = result.stdout.split("\n")[0]?.trim();
      if (result.code === 0) logger.info(`Found ${name}`, { version });
      else logger.warn(`${name} did not report a version`, { command });
    } catch (error) {
      logger.warn(`${name} is unavailable; playback will fail until it is installed`, { command, error: errorMessage(error) });
    }
  }));
}
