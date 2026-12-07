import { MusicBot } from "./bot/app.ts";
import { loadIdentity } from "./bot/identity.ts";
import { ConfigError, loadConfig } from "./config.ts";
import { checkTools } from "./utils/tools.ts";
import { createLogger, errorMessage } from "./utils/logger.ts";

async function main() {
  let config;
  try {
    config = loadConfig();
  } catch (error) {
    if (error instanceof ConfigError) {
      process.stderr.write(`Configuration error: ${error.message}\nSee .env.example for the available settings.\n`);
      return 2;
    }
    throw error;
  }
  const logger = createLogger(config.log);
  await checkTools(config.tools, logger);
  const identity = await loadIdentity(config.dataDir, config.korero.privateKey, logger);
  const bot = new MusicBot(config, identity, logger);

  let stopping: Promise<void> | undefined;
  const shutdown = (signal: string, code = 0) => {
    if (stopping) {
      logger.warn("Forced exit");
      process.exit(1);
    }
    logger.info("Shutting down", { signal });
    const deadline = setTimeout(() => {
      logger.error("Shutdown took too long; exiting");
      process.exit(1);
    }, 10_000);
    deadline.unref();
    stopping = bot.stop().catch((error: unknown) => logger.error("Error during shutdown", { error: errorMessage(error) }));
    // Exit explicitly: node-webrtc's native finalizers can abort if left to Node's own environment teardown.
    void stopping.then(() => process.exit(code));
  };
  process.on("SIGINT", () => shutdown("SIGINT"));
  process.on("SIGTERM", () => shutdown("SIGTERM"));
  bot.connection.on("fatal", (error) => {
    logger.error("Stopping: the server connection cannot be restored", { error: errorMessage(error) });
    shutdown("fatal", 1);
  });
  process.on("unhandledRejection", (reason) => logger.error("Unhandled promise rejection", { error: errorMessage(reason) }));

  try {
    await bot.start();
  } catch (error) {
    logger.error("Could not start", { error: errorMessage(error) });
    await bot.stop().catch(() => {});
    return 1;
  }
  logger.info("Ready", { prefix: config.commands.prefix });
  return undefined;
}

main().then((code) => {
  if (code !== undefined) process.exit(code);
}, (error: unknown) => {
  process.stderr.write(`Fatal: ${errorMessage(error)}\n`);
  process.exit(1);
});
