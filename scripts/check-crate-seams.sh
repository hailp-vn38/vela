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
  # Khai báo tokio ở mọi dạng: một dòng, nhiều dòng, hoặc bảng [dependencies.tokio].
  awk -v m="$manifest" '
    { line=$0; sub(/[[:space:]]*#.*/, "", line) }
    line ~ /^\[/ { in_tbl = (line ~ /\.tokio\][[:space:]]*$/); in_val=0 }
    line ~ /^[[:space:]]*tokio[[:space:]]*=/ { in_val=1 }
    in_tbl || in_val || line ~ /^[[:space:]]*tokio\.workspace/ {
      if (line ~ /workspace[[:space:]]*=[[:space:]]*true/ || line ~ /^[[:space:]]*tokio\.workspace/)
        print m ":" NR ": " $0 " [dùng tokio của workspace (bật process)]"
      if (line ~ /"process"/)
        print m ":" NR ": " $0 " [tokio feature process]"
      if (in_val && line ~ /(\}|^[[:space:]]*tokio[[:space:]]*=[[:space:]]*"[^"]*")[[:space:]]*$/) in_val=0
    }
  ' "$manifest" >>"$violations"
  grep -nvE '^[[:space:]]*#' "$manifest" | grep -E "^[0-9]+:[[:space:]]*$other([[:space:]]|\.|=)" \
    | sed "s|^|$manifest:|; s|\$| [phụ thuộc $other]|" >>"$violations"
done

if [[ -s "$violations" ]]; then
  echo "check-crate-seams: vi phạm ràng buộc seam:" >&2
  head -n 20 "$violations" >&2
  exit 1
fi
echo "check-crate-seams: OK"
