export async function artifactDigest(file: File) {
  if (file.size === 0 || file.size > 16 * 1024 * 1024)
    throw new Error('Choose a nonempty file up to 16 MiB.');
  const bytes = await file.arrayBuffer();
  const manifest = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  if (manifest?.schemaVersion !== 2 || !Array.isArray(manifest.layers) || !manifest.config) {
    throw new Error('Select an OCI image manifest, not an image index.');
  }
  for (const descriptor of [manifest.config, ...manifest.layers]) {
    if (typeof descriptor?.digest !== 'string' || !/^sha256:[a-f0-9]{64}$/.test(descriptor.digest)) {
      throw new Error('Every image component must have a pinned SHA-256 digest.');
    }
  }
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return Array.from(hash, (byte) => byte.toString(16).padStart(2, '0')).join('');
}
