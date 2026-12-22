#!/usr/bin/env bash
# Zero-dependency build + run (works with any JDK 21, no Maven needed).
set -e
cd "$(dirname "$0")"
mkdir -p out
javac -d out src/main/java/dev/answerengine/*.java
java -cp out dev.answerengine.Main "$@"
