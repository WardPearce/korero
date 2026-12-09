import { browserServerOrigin } from "./browser-session";
import { allowNativeServer, inspectNativeServer, nativeTransport, type CertificateContact } from "./transport";

export type { CertificateContact };

/** Whether this client can approve a private server certificate by its fingerprint. */
export function certificateApproval() {
  return nativeTransport();
}

/** Reads the certificate a server presents, without sending credentials. */
export function inspectServer(address: string) {
  return inspectNativeServer(browserServerOrigin(address));
}

/**
 * Accepts the server's certificate for later requests. A null fingerprint allows only
 * a publicly trusted certificate. Returns the server origin.
 */
export function trustServer(origin: string, fingerprint: string | null) {
  return allowNativeServer(origin, fingerprint);
}
