"""Use an isolated PulseAudio server with no physical inputs or outputs."""
import os
from pathlib import Path
import subprocess
import tempfile
import time


def exercise(binary, cases):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        socket = root / "pulse.sock"
        config = root / "audio.pa"
        config.write_text(f"""load-module module-native-protocol-unix socket={socket} auth-anonymous=1
load-module module-null-sink sink_name=meetily_test_a sink_properties=device.description=Test
load-module module-null-sink sink_name=meetily_test_b sink_properties=device.description=Test
load-module module-remap-source master=meetily_test_b.monitor source_name=test_mic
set-default-sink meetily_test_b
set-default-source test_mic
load-module module-sine sink=meetily_test_a frequency=440
load-module module-sine sink=meetily_test_b frequency=440
""")
        sample = root / "speech.wav"
        subprocess.run(["espeak-ng", "-v", "en-us+m3", "-s", "145", "-w", sample,
                        "Hello I am here to discuss our revised launch schedule and next steps for the product team."],
                       check=True)
        env = dict(os.environ, HOME=directory, XDG_RUNTIME_DIR=directory,
                   PULSE_SERVER=f"unix:{socket}", TEST_AUDIO_PATH=str(sample))
        server = subprocess.Popen(["pulseaudio", "-n", "-F", config, "--exit-idle-time=-1",
                                   "--daemonize=no", "--log-level=error"], env=env)
        try:
            for _ in range(100):
                if server.poll() is not None:
                    raise RuntimeError("Virtual audio server exited")
                if socket.exists() and subprocess.run(["pactl", "info"], env=env,
                                                       capture_output=True, timeout=3).returncode == 0:
                    break
                time.sleep(0.05)
            else:
                raise TimeoutError("Virtual audio server not ready")
            result = subprocess.run([binary, "--ignored", "--exact", "--nocapture", "--test-threads=1",
                                     *sorted(cases)], env=env, text=True, stdout=subprocess.PIPE, timeout=75)
            print(result.stdout, flush=True)
            result.check_returncode()
            if f"{len(cases)} passed; 0 failed; 0 ignored;" not in result.stdout:
                raise ValueError("Missing virtual audio tests")
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
