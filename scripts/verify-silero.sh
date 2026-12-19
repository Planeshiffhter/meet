#!/usr/bin/env bash
# Run the vendored crate outside the workspace without modifying a checkout.
set -euo pipefail

source_dir="$PWD/vendor/silero-rs"
fixtures="${MEET_SILERO_AUDIO_DIR:-$source_dir/tests/audio}"
temp="$(mktemp -d)"
trap 'rm -rf -- "$temp"' EXIT
cp -R "$source_dir"/{src,models,benches,README.md,Cargo.toml,Cargo.lock} "$temp/"
mkdir -p "$temp/tests/audio"
cd "$temp"
# This upstream tree contains the same six LFS object IDs as the vendor tree.
upstream=https://media.githubusercontent.com/media/emotechlab/silero-rs/d169126ad412f8c4e47562a84e8ed1748ff3c826/tests/audio
while read -r digest file; do
  if [[ -n "${MEET_SILERO_AUDIO_DIR:-}" || $(stat -c %s "$fixtures/$file") -gt 1024 ]]; then
    cp "$fixtures/$file" "tests/audio/$file"
  else
    curl --fail --silent --show-error --location --retry 3 \
      "$upstream/$file" -o "tests/audio/$file"
  fi
  printf '%s  tests/audio/%s\n' "$digest" "$file" | sha256sum --check
done <<'WAVS'
b5b97e7c3ddd8f08f7f3c914c09a62b7ee315e119cba06abf671326c1d96ba9c  birds.wav
290c4c1d2cdc774dfe6af34d3874b6f134284ac10bab5dbe2fbe628d2fcc2e4b  rooster.wav
3ba6b72c9b739b15373120635d4b8b5950677af55d30dd355ed5f89fd0c36c2f  sample_1.wav
b1d3bdbf1d5b31a8c971c6606e98d6676d5692645992bafb7337b49afe846666  sample_2.wav
5d1a0cdeab30cfe6eed8eb00a8e773f0ed1245785767ac96db8d35b3813b00ac  sample_3.wav
0fe244840f3ba1175f4b3dfeb8cbefcb45613b406d56e75a7aebc98106b36cf0  sample_4.wav
WAVS

# Keep this crate's independent libtest output distinct from the app's suite.
cargo test --locked --lib -- --test-threads=1 2>&1 | tee report | sed 's/^/[silero] /'
grep -Eq '^test result: ok\. (1[89]|[2-9][0-9]|[1-9][0-9]{2,}) passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' report
