"""Run the native suites without filters and fail on missing or unexpected ignores."""
import re
import subprocess

# Only these exact Linux cases need a live device/server or independent audio.
IGNORES = {
    "audio::capture::pulse_linux::tests::" + name for name in (
        "graceful_closeout_on_an_isolated_virtual_sink", "test_capture_reads_nonzero_samples",
        "test_exact_ids_with_duplicate_descriptions", "test_list_sinks", "test_list_sources",
    )
} | {"audio::system_detector::tests::test_system_audio_detector",
     "audio::import::tests::test_import_pipeline_decode_vad"}

RACES = ("racing_stops_have_one_owner_until_both_attempt_admission",
         "concurrent_syncs_share_one_request",
         "concurrent_summary_language_writes_preserve_both_fields")


def check_output(output, minimum, allowed):
    ignored = set(re.findall(r"^test (\S+) \.\.\. ignored", output, re.M))
    summary = re.findall(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; (\d+) filtered out", output)
    if len(summary) != 1:
        raise ValueError("Missing or ambiguous test result")
    passed, skipped, filtered = map(int, summary[0])
    if passed < minimum or ignored != allowed or skipped != len(ignored) or filtered:
        raise ValueError(f"Missing or filtered tests. Unexpected ignore changes: {ignored ^ allowed}")


def run():
    for package, target, minimum, allowed in (
        ("meetily", "--lib", 376, IGNORES), ("llama-helper", "--bin=llama-helper", 2, set())
    ):
        result = subprocess.run(["cargo", "test", "--locked", "-p", package, target, "--",
                                 "--test-threads=1", "--color=never"], stdout=subprocess.PIPE, text=True)
        print(result.stdout, flush=True)
        result.check_returncode()
        check_output(result.stdout, minimum, allowed)
        if package == "meetily":
            # Exercise controlled interleavings repeatedly. Never retry an error.
            for name in RACES:
                if f"::{name} ... ok" not in result.stdout:
                    raise ValueError(f"Missing concurrency case: {name}")
            for _ in range(3):
                repeat = subprocess.run(["cargo", "test", "--locked", "-q", "-p", "meetily",
                                         "--lib", "--", *RACES, "--test-threads=3"],
                                        text=True, stdout=subprocess.PIPE)
                print(repeat.stdout)
                repeat.check_returncode()
                if "3 passed; 0 failed; 0 ignored;" not in repeat.stdout:
                    raise ValueError("Concurrency checks missing")


if __name__ == "__main__":
    run()
