#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$1" && pwd -P)
app=$(cd "$2" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
gradle=("$root/apps/android/gradlew" "-PfrickTestRepository=$tmp/repository")
if [[ "${FRICK_GRADLE_OFFLINE:-}" == 1 ]]; then gradle+=(--offline); fi
"${gradle[@]}" -p "$root/apps/android" :frick:publishReleasePublicationToCandidateRepository
python3 "$root/scripts/check-android-artifacts.py" "$tmp/repository"
test "$(grep -c 'implementation("dev.frick:' "$app/build.gradle.kts")" -eq 1
if grep -Fq 'project(":frick")' "$app/build.gradle.kts"; then
  echo "Expected a Maven dependency" >&2
  exit 1
fi
"${gradle[@]}" -p "$app" assembleDebug assembleDebugAndroidTest
"${gradle[@]}" -p "$app" dependencies --configuration debugRuntimeClasspath > "$tmp/runtime"
if grep -q 'androidx.compose' "$tmp/runtime"; then echo "Unexpected Compose runtime" >&2; exit 1; fi
# Preserve the generated app. Build the UI option in a separate project.
mkdir "$tmp/ui"
cp -R "$app/src" "$app"/*.gradle.kts "$app/gradle.properties" "$tmp/ui/"
ln -s "$app/../generated" "$tmp/generated"
cd "$tmp/ui"
python3 - <<'PY'
from pathlib import Path
p = Path("build.gradle.kts")
s = p.read_text().replace('plugins {', 'plugins {\n    id("org.jetbrains.kotlin.plugin.compose") version "2.3.21"')
line, = [line for line in s.splitlines() if 'implementation("dev.frick:' in line]
p.write_text(s.replace(line, line + ' { capabilities { requireCapability("dev.frick:frick-client-ui") } }'))
PY
cat >src/main/kotlin/UiProbe.kt <<'KT'
import androidx.compose.runtime.Composable
import dev.frick.design.FrickDesignTheme
import dev.frick.client.compose.UseFrickEvents
import kotlinx.coroutines.flow.SharedFlow

@Composable
fun UiProbe(events: SharedFlow<String>) {
    FrickDesignTheme { UseFrickEvents(events) {} }
}
KT
"${gradle[@]}" assembleDebug assembleDebugAndroidTest
