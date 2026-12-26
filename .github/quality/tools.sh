#!/bin/bash
set -euo pipefail
cd "$1"
fetch() {
  curl -fsSL --retry 3 --max-time 120 "https://github.com/$1/releases/download/v$2/${3}_${2}_linux_$4.tar.gz" -o "$3.tar.gz"
  echo "$5  $3.tar.gz" | sha256sum --check
  tar -xzf "$3.tar.gz" "$3"
}
fetch rhysd/actionlint 1.7.12 actionlint amd64 8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
fetch gitleaks/gitleaks 8.30.1 gitleaks x64 551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
