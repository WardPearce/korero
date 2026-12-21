export function messageFrom(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error && typeof error.message === "string") {
    return error.message;
  }
  return "The request could not be completed.";
}

/** The protocol version this SDK speaks. Version 2 references roles by ID. */
export const PROTOCOL_VERSION = 2;

/** The server does not speak {@link PROTOCOL_VERSION}; it needs updating before this client can connect. */
export class ServerOutdatedError extends Error {
  constructor() {
    super("This server runs an older version of Korero. Ask its admin to update it.");
    this.name = "ServerOutdatedError";
  }
}

/** The voice channel uses end-to-end encrypted voice, which this client didn't offer when it connected. */
export class E2eeUnsupportedError extends Error {
  readonly code = "E2EE_UNSUPPORTED";
  constructor(message = "This channel uses end-to-end encrypted voice, which this client does not support.") {
    super(message);
    this.name = "E2eeUnsupportedError";
  }
}

/** An error from the server, with its protocol error code when it sent one. */
export function requestError(error: unknown): Error & { code?: string } {
  if (error && typeof error === "object" && "value" in error) {
    const value = error.value;
    if (value && typeof value === "object" && "error" in value) {
      const detail = value.error;
      const code = detail && typeof detail === "object" && "code" in detail && typeof detail.code === "string" ? detail.code : undefined;
      if (code === "E2EE_UNSUPPORTED") return new E2eeUnsupportedError(messageFrom(detail));
      const result: Error & { code?: string } = new Error(messageFrom(detail));
      if (code) result.code = code;
      return result;
    }
    return new Error(messageFrom(value));
  }
  return new Error(messageFrom(error));
}

