#!/usr/bin/env bash
# Kiểm tra ràng buộc seam của crates/orchestrator và crates/wiki
# (spec orchestrator-wiki-crates, ticket 01). Chạy từ bất kỳ đâu; exit 1 khi vi phạm.
set -uo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$repo_root"

violations="$(mktemp)"
trap 'rm -f "$violations"' EXIT

# Quét mã nguồn: orchestrator toàn bộ src, wiki trừ src/bin/.
scan_sources() {
  local pattern="$1" reason="$2"
  grep -rnE --include='*.rs' --exclude-dir=bin "$pattern" crates/orchestrator/src crates/wiki/src 2>/dev/null \
    | sed "s|\$| [$reason]|" >>"$violations"
}

scan_sources 'std::env::var|env::var\(|dotenv' 'đọc env/config'
scan_sources 'std::process::Command|tokio::process' 'spawn process'
scan_sources 'axum|tracing_subscriber' 'axum/cấu hình logging'

# Cargo.toml: bỏ dòng comment trước khi so khớp.
for crate in orchestrator wiki; do
  manifest="crates/$crate/Cargo.toml"
  other=$([[ "$crate" == orchestrator ]] && echo wiki || echo orchestrator)
  [[ -f "$manifest" ]] || continue
  grep -nvE '^[[:space:]]*#' "$manifest" | grep -E 'tokio\.workspace[[:space:]]*=[[:space:]]*true|tokio[[:space:]]*=[[:space:]]*\{[[:space:]]*workspace[[:space:]]*=[[:space:]]*true' \
    | sed "s|^|$manifest:|; s|\$| [dùng tokio của workspace (bật process)]|" >>"$violations"
  # Dòng khai tokio (một dòng) có feature "process".
  grep -nvE '^[[:space:]]*#' "$manifest" | grep -E '^[0-9]+:[[:space:]]*tokio[[:space:]]*=.*"process"' \
    | sed "s|^|$manifest:|; s|\$| [tokio feature process]|" >>"$violations"
  grep -nvE '^[[:space:]]*#' "$manifest" | grep -E "^[0-9]+:[[:space:]]*$other([[:space:]]|\.|=)" \
    | sed "s|^|$manifest:|; s|\$| [phụ thuộc $other]|" >>"$violations"
done

if [[ -s "$violations" ]]; then
  echo "check-crate-seams: vi phạm ràng buộc seam:" >&2
  head -n 20 "$violations" >&2
  exit 1
fi
echo "check-crate-seams: OK"
