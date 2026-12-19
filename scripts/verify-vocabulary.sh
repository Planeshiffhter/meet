#!/usr/bin/env bash
# Use only public, pinned weights and synthetic speech. Never read a user profile.
set -euo pipefail
test_dir=$(mktemp -d)
trap 'rm -rf -- "$test_dir"' EXIT
whisper=whisper-en-q5_1.bin
catalog=ggml-tiny-q5_1.bin
if [[ -n "${MEET_HOTWORD_TEST_DIR:-}" ]]; then
  offline=$(realpath "$MEET_HOTWORD_TEST_DIR")
  ln -s "$offline/$whisper" "$test_dir/$whisper"
  ln -s "$offline/$catalog" "$test_dir/$catalog"
  ln -s "$offline/parakeet" "$test_dir/parakeet"
else
  curl --fail --silent --show-error --location --retry 3 --max-time 240 \
    'https://raw.githubusercontent.com/bnosac/audio.whisper/03904914c7dd3b35b15719a6b4901635dedcdbb9/inst/repo/ggml-tiny.en-q5_1.bin' -o "$test_dir/$whisper"
  curl --fail --silent --show-error --location --retry 3 --max-time 240 \
    'https://raw.githubusercontent.com/bnosac/audio.whisper/03904914c7dd3b35b15719a6b4901635dedcdbb9/inst/repo/ggml-tiny-q5_1.bin' -o "$test_dir/$catalog"
  curl --fail --silent --show-error --location --retry 3 --max-time 600 \
    'https://github.com/Kieirra/murmure-model/releases/download/1.0.0/parakeet-tdt-0.6b-v3-int8.zip' -o "$test_dir/parakeet.zip"
  (
    cd "$test_dir"
    echo 'c5d0197e0b98552d8b88c569dbd9715199b68f6d0de17045b96e8541d4f75c03  parakeet.zip' | sha256sum --check
    python3 - <<'PY'
from pathlib import Path
from shutil import copyfileobj
from zipfile import ZipFile
folder = Path("parakeet")
folder.mkdir()
with ZipFile("parakeet.zip") as archive:
    for name in ("encoder-model.int8.onnx", "decoder_joint-model.int8.onnx", "nemo128.onnx", "vocab.txt"):
        with archive.open(f"parakeet-tdt-0.6b-v3-int8/{name}") as src, (folder / name).open("xb") as dst:
            copyfileobj(src, dst)
PY
  )
fi
for stem in luma novera control; do
  gzip -dc "frontend/src-tauri/tests/fixtures/vocabulary/$stem.f32.gz" > "$test_dir/$stem.f32"
done
(
  cd "$test_dir"
  sha256sum --check <<'HASH'
818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7  ggml-tiny-q5_1.bin
c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b  whisper-en-q5_1.bin
6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09  parakeet/encoder-model.int8.onnx
eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70  parakeet/decoder_joint-model.int8.onnx
d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d  parakeet/vocab.txt
a9fde1486ebfcc08f328d75ad4610c67835fea58c73ba57e3209a6f6cf019e9f  parakeet/nemo128.onnx
a3cb7d4ad0a340b8ec4446d025a9310c8b5f2aa014aff812d0cfee56f2dc6cdf  luma.f32
b583f4bda707ffd6f8d2d0b61b609a393dab90e3b01c23134b61d564ae0b77d1  novera.f32
a2e3e5808d64553f37a951ec8145422e189008117319325914e94265a682da82  control.f32
HASH
)
export MEET_HOTWORD_TEST_DIR="$test_dir"
cargo test --locked -p meetily --lib --features vocabulary-model-tests -- --nocapture --test-threads=1 audio::hotwords:: parakeet_engine::model::inference_tests:: 2>&1 | tee "$test_dir/report"
grep -Eq 'test result: ok\. (1[7-9]|[2-9][0-9]|[1-9][0-9]{2,}) passed; 0 failed; 0 ignored;' "$test_dir/report"
grep -Fq '::local_decoders_accept_vocabulary_changes_and_return_to_the_original_result ...' "$test_dir/report"
grep -Fq '::multilingual_catalog_model_preserves_names_context_and_clearing ...' "$test_dir/report"
grep -Fq '::full_window_without_a_name_retries_with_original_parameters ...' "$test_dir/report"
grep -Fq '::second_alignment_requires_the_same_target_and_preserves_decoder_timing ...' "$test_dir/report"
grep -Fq '::name_retries_stop_on_changed_context_or_exhausted_bound_and_propagate_errors ...' "$test_dir/report"
