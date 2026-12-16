#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
HOOK_BIN="$REPO_ROOT/src-tauri/bin/irisport-hook"
export PATH="$HOME/.cargo/bin:$PATH"

validate_run_id() {
  local run_id="${1:-}"
  if [[ -z "$run_id" || ! "$run_id" =~ ^[A-Za-z0-9._-]+$ ]]; then
    echo "[verify-irisport] Invalid or empty run-id: '$run_id' (allowed: A-Za-z0-9._-)" >&2
    exit 2
  fi
}

cmd_doctor() {
  echo "repo_root=$REPO_ROOT"
  echo "git_head=$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)"
  if [[ -x "$HOOK_BIN" ]]; then
    echo "hook_bin=ok ($HOOK_BIN)"
  else
    echo "hook_bin=MISSING_OR_NOT_EXECUTABLE ($HOOK_BIN)" >&2
    echo "Run: bash $REPO_ROOT/scripts/prepare-hook.sh" >&2
    return 1
  fi
  if command -v cargo >/dev/null 2>&1; then
    echo "cargo=$(command -v cargo)"
  else
    echo "cargo=MISSING" >&2
    return 1
  fi
  if command -v node >/dev/null 2>&1 && command -v npm >/dev/null 2>&1; then
    echo "node=$(node -v) npm=$(npm -v)"
  else
    echo "node_or_npm=MISSING" >&2
    return 1
  fi
  local dev_status
  dev_status="$(bash "$REPO_ROOT/scripts/dev.sh" status 2>&1 || true)"
  echo "dev_status=$(echo "$dev_status" | tr '\n' ' ' | sed 's/  */ /g')"
  echo "isolation_note=Tauri GUI uses single-instance lock + strict port 1438; never launch a second GUI while dev is running."
}

cmd_build() {
  cd "$REPO_ROOT"
  bash scripts/prepare-hook.sh
  cargo test --manifest-path hook/Cargo.toml
  cargo test --manifest-path src-tauri/Cargo.toml
  npm run build
}

cmd_drive_hook() {
  local source="${1:-}"
  local payload="${2:-}"
  local run_id="${3:-$(date +%s)-$$}"
  if [[ -z "$source" || -z "$payload" ]]; then
    echo "Usage: verify-irisport.sh drive-hook <source> <payload-json> [run-id]" >&2
    exit 2
  fi
  validate_run_id "$run_id"
  if [[ ! -x "$HOOK_BIN" ]]; then
    echo "[verify-irisport] Hook binary missing or not executable: $HOOK_BIN" >&2
    exit 1
  fi

  local scratch_dir="/tmp/irisport-verify-$run_id"
  local proof_dir="/tmp/irisport-proof-$run_id"
  mkdir -p "$scratch_dir" "$proof_dir"

  local out_file stderr_file
  out_file="$(mktemp)"
  stderr_file="$(mktemp)"
  local rc=0
  set +e
  printf '%s' "$payload" | IRISPORT_HOME="$scratch_dir" "$HOOK_BIN" --source "$source" >"$out_file" 2>"$stderr_file"
  rc=$?
  set -e

  local stdout_text stderr_text
  stdout_text="$(cat "$out_file")"
  stderr_text="$(cat "$stderr_file")"
  rm -f "$out_file" "$stderr_file"

  shopt -s nullglob
  local inbox_files=("$scratch_dir"/events/inbox/*.json)
  shopt -u nullglob

  local copied=0
  for f in "${inbox_files[@]}"; do
    cp "$f" "$proof_dir/$(basename "$f")"
    copied=$((copied + 1))
  done

  local transcript="$proof_dir/${source}-result.txt"
  {
    echo "timestamp=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "source=$source"
    echo "run_id=$run_id"
    echo "command=IRISPORT_HOME=$scratch_dir $HOOK_BIN --source $source"
    echo "payload=$payload"
    echo "exit_code=$rc"
    echo "stdout=$stdout_text"
    echo "stderr=$stderr_text"
    echo "inbox_count=$copied"
    for f in "${inbox_files[@]}"; do
      echo "inbox_file=$(basename "$f") content=$(cat "$f")"
    done
  } >>"$transcript"

  echo "proof_dir=$proof_dir"
  echo "transcript=$transcript"
  echo "source=$source exit_code=$rc stdout=$stdout_text inbox_count=$copied"
  return "$rc"
}

cmd_cleanup() {
  local run_id="${1:-}"
  validate_run_id "$run_id"
  local scratch_dir="/tmp/irisport-verify-$run_id"
  if [[ -d "$scratch_dir" ]]; then
    rm -rf "$scratch_dir"
    echo "removed_scratch=$scratch_dir"
  else
    echo "scratch_already_absent=$scratch_dir"
  fi
}

case "${1:-}" in
  doctor)
    shift
    cmd_doctor "$@"
    ;;
  build)
    shift
    cmd_build "$@"
    ;;
  drive-hook)
    shift
    cmd_drive_hook "$@"
    ;;
  cleanup)
    shift
    cmd_cleanup "$@"
    ;;
  *)
    echo "Usage: $0 {doctor|build|drive-hook <source> <payload-json> [run-id]|cleanup <run-id>}" >&2
    exit 2
    ;;
esac
