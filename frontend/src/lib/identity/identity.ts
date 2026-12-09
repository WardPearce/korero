import { t } from "#lib/i18n";
import { requestError, type RelayResponse } from "../connection/client";
import { exportBrowserIdentity } from "./browser-identity";
import { browserSessions } from "../connection/browser-session";
import type { DeviceIdentity, IdentityAction, IdentityAuthentication } from "korero-chat/source";

let activeIdentity: DeviceIdentity | undefined;
export function getIdentity() {
  return activeIdentity;
}

export function setIdentity(identity?: DeviceIdentity) {
  activeIdentity = identity;
}

function requireIdentity() {
  const identity = getIdentity();
  if (!identity) throw new Error(t("errors.signInFirst"));
  return identity;
}

export async function exportIdentity(passphrase: string) {
  const { privateKey } = requireIdentity();
  return exportBrowserIdentity(privateKey, passphrase);
}

export async function authenticateIdentity(origin: string, serverId: string, deviceName: string, action: IdentityAction,
  onWork?: IdentityAuthentication["onWork"]) {
  const identity = requireIdentity();
  return browserSessions.session(origin).authenticate({ serverId, deviceName, action, identity, onWork });
}

export function identityError(result: RelayResponse) {
  return requestError({ value: result.body });
}
