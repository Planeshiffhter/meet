const encoder = new TextEncoder();
const hex = (bytes: Uint8Array) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
async function roomKey(raw: string) {
  if (!/^[0-9a-f]{64}$/i.test(raw)) throw new Error('Use a 256-bit room key.');
  const bytes = Uint8Array.from(raw.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
  try {
    const commitment = hex(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)));
    const key = await crypto.subtle.importKey('raw', bytes, 'AES-GCM', false, ['encrypt', 'decrypt']);
    return { key, commitment };
  } finally {
    bytes.fill(0);
  }
}

function context(tenant: string, scope: string, commitment: string) {
  if (!tenant.trim() || !/^[A-Za-z0-9_./-]{1,128}$/.test(scope))
    throw new Error('Invalid workspace or room.');
  return encoder.encode(JSON.stringify(['R10-F18', tenant, scope, commitment]));
}

export async function seal(tenant: string, scope: string, raw: string, text: string) {
  const data = encoder.encode(text);
  // Leave space under the 64 KiB transport cap for base64url and the PATCH envelope.
  if (!data.length || data.length > 48_000) throw new Error('Use 1 to 48000 bytes.');
  const { key, commitment } = await roomKey(raw);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const additionalData = context(tenant, scope, commitment);
  const sealed = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData }, key, data);
  const bytes = new Uint8Array(12 + sealed.byteLength);
  bytes.set(iv);
  bytes.set(new Uint8Array(sealed), 12);
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return {
    vault_scope: scope,
    client_key_commitment_sha256: commitment,
    sealed_envelope_aes256_gcm: btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, ''),
  };
}

export type Envelope = Awaited<ReturnType<typeof seal>>;
export async function openEnvelope(tenant: string, raw: string, envelope: Envelope) {
  const { key, commitment } = await roomKey(raw);
  if (commitment !== envelope.client_key_commitment_sha256) throw new Error('Room key mismatch.');
  const token = envelope.sealed_envelope_aes256_gcm;
  if (!/^[A-Za-z0-9_-]{39,87419}$/.test(token)) throw new Error('Invalid sealed record.');
  const bytes = Uint8Array.from(atob(token.replaceAll('-', '+').replaceAll('_', '/')), (c) =>
    c.charCodeAt(0),
  );
  const additionalData = context(tenant, envelope.vault_scope, commitment);
  const plain = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: bytes.slice(0, 12), additionalData },
    key,
    bytes.slice(12),
  );
  return new TextDecoder('utf-8', { fatal: true }).decode(plain);
}

// A recovery code is a separate random key. The offline packet binds both
// identifiers and a distinct use to the tag. Neither belongs in Operations.
function recoveryContext(tenant: string, scope: string) {
  if (!tenant.trim() || tenant.length > 256 || !/^[A-Za-z0-9_./-]{1,128}$/.test(scope)) {
    throw new Error('Invalid workspace or room.');
  }
  return encoder.encode(JSON.stringify(['meet.vault.recovery.v1', tenant, scope]));
}

export async function protectRoomKey(tenant: string, scope: string, raw: string) {
  const additionalData = recoveryContext(tenant, scope);
  if (!/^[0-9a-f]{64}$/i.test(raw)) throw new Error('Invalid room key.');
  const codeBytes = crypto.getRandomValues(new Uint8Array(32));
  const plain = Uint8Array.from(raw.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
  try {
    const key = await crypto.subtle.importKey('raw', codeBytes, 'AES-GCM', false, ['encrypt']);
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData }, key, plain);
    return { code: hex(codeBytes), packet: hex(iv) + hex(new Uint8Array(data)) };
  } finally {
    plain.fill(0);
    codeBytes.fill(0);
  }
}

export async function recoverRoomKey(tenant: string, scope: string, code: string, packet: string) {
  const additionalData = recoveryContext(tenant, scope);
  if (!/^[0-9a-f]{120}$/i.test(packet)) throw new Error('Invalid recovery packet.');
  const { key } = await roomKey(code);
  const data = Uint8Array.from(packet.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
  const plain = new Uint8Array(
    await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: data.slice(0, 12), additionalData },
      key,
      data.slice(12),
    ),
  );
  try {
    return hex(plain);
  } finally {
    plain.fill(0);
  }
}

export async function migrateEnvelope(
  tenant: string,
  source: Envelope,
  oldKey: string,
  destination: string,
  newKey: string,
) {
  if (source.vault_scope === destination || oldKey.toLowerCase() === newKey.toLowerCase()) {
    throw new Error('Use a new room and a fresh room key.');
  }
  const text = await openEnvelope(tenant, oldKey, source);
  return seal(tenant, destination, newKey, text);
}
