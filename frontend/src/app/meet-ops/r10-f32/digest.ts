export async function artifactDigest(file: File) {
  if (file.size === 0 || file.size > 16 * 1024 * 1024)
    throw new Error('Choose a nonempty file up to 16 MiB.');
  const bytes = await file.arrayBuffer();
  if (!WebAssembly.validate(bytes)) throw new Error('Invalid WebAssembly module.');
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return Array.from(hash, (byte) => byte.toString(16).padStart(2, '0')).join('');
}
