# Vocabulary regression audio

The three synthetic English utterances are gzip-compressed little-endian mono 32-bit float PCM at 16 kHz. No meeting audio or voice profiles are included.

| File | Reference speech | Purpose |
| --- | --- | --- |
| `luma.f32.gz` | We use Luma Zentro in the office. | Word-boundary and competing-token regression |
| `novera.f32.gz` | Today we met with Novera Systems about our project. | Check the entire sentence, including the unrelated phrase after the name |
| `control.f32.gz` | The weekly planning meeting is scheduled for Tuesday. | Hints must preserve each engine’s baseline, including any pre-existing error |

Run `bash scripts/verify-vocabulary.sh` from the repository root. It pins the public Whisper Tiny.en and multilingual Tiny Q5_1 weights plus all four Parakeet TDT v3 INT8 model files and verifies every input by SHA-256. The downloads are public mirrors of the [Whisper](https://huggingface.co/ggerganov/whisper.cpp) and [Parakeet](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) exports. No model weights are committed. Offline, set `MEET_HOTWORD_TEST_DIR` to a folder containing `whisper-en-q5_1.bin`, `ggml-tiny-q5_1.bin` and `parakeet/{encoder-model.int8.onnx,decoder_joint-model.int8.onnx,nemo128.onnx,vocab.txt}`. The runner verifies those files and uses the repository's speech fixtures.

The test exercises greedy and beam-search Whisper decoding, the application’s adaptive desktop and live Whisper settings, and the real Parakeet pipeline. The English-only regression loads Tiny.en under the catalog filename in an isolated profile. A second test loads the actual multilingual `ggml-tiny-q5_1.bin` in a different profile, checks the model reports multilingual support and exercises both desktop and live decoding with English input. These tests check names, surrounding words, unaffected speech and clearing the dictionary without unloading models. The Parakeet test also checks timestamp bounds. A third test pads the control to one feature hop below a 30-second window and requires the unprompted trie path to retry with its original parameters and restore the baseline transcript. Testing English on a multilingual model does not establish accuracy in other languages. These clips were used in development. They cannot measure the tracker’s 65% target. For that decision use a separate, predeclared set of speakers, names, accents and negative controls. Report paired name-word substitutions, deletions and insertions per reference word for each engine before and after hints. Report ordinary-word error and false insertions separately. A zero-error baseline makes relative reduction undefined.

The mandatory CI command is `bash scripts/verify-vocabulary.sh`. It enables `vocabulary-model-tests` in the Rust test build after checking the model and fixture hashes. The script requires the named real-model cases to run, with zero ignored cases. The default offline library suite does not load these weights.
