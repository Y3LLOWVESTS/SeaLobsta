#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: bash scripts/check_report_guardrails.sh <report.txt> [more reports...]" >&2
  exit 2
fi

extract_exact_key() {
  local file="$1"
  local key="$2"
  awk -v key="$key" '
    index($0, key "=") == 1 {
      print substr($0, length(key) + 2)
      exit
    }
  ' "$file"
}

extract_token_key() {
  local file="$1"
  local key="$2"
  awk -v key="$key" '
    {
      for (i = 1; i <= NF; i++) {
        if ($i ~ ("^" key "=")) {
          sub("^" key "=", "", $i)
          print $i
          exit
        }
      }
    }
  ' "$file"
}

metric_or_fallback() {
  local file="$1"
  local primary_key="$2"
  local fallback_key="${3:-}"
  local value

  value="$(extract_exact_key "$file" "$primary_key" || true)"
  if [[ -n "$value" ]]; then
    printf "%s" "$value"
    return 0
  fi

  if [[ -n "$fallback_key" ]]; then
    value="$(extract_token_key "$file" "$fallback_key" || true)"
    if [[ -n "$value" ]]; then
      printf "%s" "$value"
      return 0
    fi
  fi

  printf "%s" "-"
}

guardrail_note_for_fields() {
  local rejects="${1:-}"
  local open_pos="${2:-}"
  local dust_ignored="${3:-}"

  if [[ "$rejects" =~ ^[0-9]+$ ]] && (( rejects > 0 )); then
    printf "%s" "fail_rejects"
    return 0
  fi
  if [[ "$open_pos" =~ ^[0-9]+$ ]] && (( open_pos > 0 )); then
    printf "%s" "fail_open_positions"
    return 0
  fi
  if [[ "$dust_ignored" =~ ^[0-9]+$ ]] && (( dust_ignored > 0 )); then
    printf "%s" "fail_dust_leftovers"
    return 0
  fi

  if [[ "$rejects" == "-" || "$open_pos" == "-" || "$dust_ignored" == "-" ]]; then
    printf "%s" "-"
  else
    printf "%s" "pass"
  fi
}

derive_guardrail_pass_from_fields() {
  local rejects="${1:-}"
  local open_pos="${2:-}"
  local dust_ignored="${3:-}"
  local note

  note="$(guardrail_note_for_fields "$rejects" "$open_pos" "$dust_ignored")"
  if [[ "$note" == "pass" ]]; then
    printf "%s" "1"
  elif [[ "$note" == "-" ]]; then
    printf "%s" "-"
  else
    printf "%s" "0"
  fi
}

overall_ok=1

printf "%-48s %-11s %-22s %-9s %-10s %-12s
"   "report" "guardrail" "note" "rejects" "open_pos" "dust_left"

for rep in "$@"; do
  if [[ ! -f "$rep" ]]; then
    echo "Missing report: $rep" >&2
    overall_ok=0
    continue
  fi

  pass="$(metric_or_fallback "$rep" "compare_guardrail_pass" "")"
  note="$(metric_or_fallback "$rep" "compare_guardrail_note" "")"
  rejects="$(metric_or_fallback "$rep" "compare_rejects_total" "rejects_total")"
  open_pos="$(metric_or_fallback "$rep" "compare_open_positions_count" "")"
  dust_left="$(metric_or_fallback "$rep" "compare_dust_open_positions_ignored" "")"

  if [[ "$pass" == "-" ]]; then
    pass="$(derive_guardrail_pass_from_fields "$rejects" "$open_pos" "$dust_left")"
  fi
  if [[ "$note" == "-" ]]; then
    note="$(guardrail_note_for_fields "$rejects" "$open_pos" "$dust_left")"
  fi

  printf "%-48s %-11s %-22s %-9s %-10s %-12s
"     "$rep"     "$pass"     "$note"     "$rejects"     "$open_pos"     "$dust_left"

  if [[ "$pass" != "1" ]]; then
    overall_ok=0
  fi
done

if [[ "$overall_ok" != "1" ]]; then
  exit 1
fi
