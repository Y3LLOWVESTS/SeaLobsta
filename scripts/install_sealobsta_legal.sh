#!/usr/bin/env bash
set -euo pipefail

# Installer revision: 3 (stdlib-only; no tomllib/tomli dependency)

MODE="dry-run"
ROOT_OVERRIDE=""

usage() {
  cat <<'EOF'
SeaLobsta legal-document installer

Usage:
  bash scripts/install_sealobsta_legal.sh [--dry-run] [--apply] [--root PATH]

Modes:
  --dry-run   Preview changes without writing anything (default).
  --apply     Apply changes and back up replaced files under .license-backups/.

Options:
  --root PATH Override repository root detection.
  -h, --help  Show this help.

The installer:
  * places LICENSE, LICENSE-MIT, LICENSE-APACHE, NOTICE, and DISCLAIMER.md
    at the repository root and discovered first-party Cargo/npm package roots;
  * inserts or refreshes the paused/experimental notice at the top of README;
  * sets first-party package license metadata to "MIT OR Apache-2.0";
  * adds Stevan White as author only when author metadata is absent;
  * excludes generated, vendored, and third-party directories;
  * validates JSON and uses TOML parsing/Cargo metadata when available;
  * is dry-run-first and idempotent.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      MODE="dry-run"
      shift
      ;;
    --apply)
      MODE="apply"
      shift
      ;;
    --root)
      [[ $# -ge 2 ]] || { echo "error: --root requires a path" >&2; exit 2; }
      ROOT_OVERRIDE="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -n "$ROOT_OVERRIDE" ]]; then
  ROOT="$(cd "$ROOT_OVERRIDE" && pwd)"
else
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  if command -v git >/dev/null 2>&1 && git -C "$SCRIPT_DIR" rev-parse --show-toplevel >/dev/null 2>&1; then
    ROOT="$(git -C "$SCRIPT_DIR" rev-parse --show-toplevel)"
  else
    ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
  fi
fi

command -v python3 >/dev/null 2>&1 || {
  echo "error: python3 is required" >&2
  exit 1
}

python3 - "$ROOT" "$MODE" <<'PY'
from __future__ import annotations

import datetime as dt
import difflib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Iterable, List, Optional, Set, Tuple

# This installer deliberately does not import tomllib or tomli. Cargo is the
# authoritative TOML validator. When Cargo is unavailable, package manifests
# are identified conservatively by locating an exact [package] table.

def has_cargo_package_table(text: str) -> bool:
    header_re = re.compile(r"^\s*\[package\]\s*(?:#.*)?$")
    return any(header_re.match(line) for line in text.splitlines())

ROOT = Path(sys.argv[1]).resolve()
MODE = sys.argv[2]
APPLY = MODE == "apply"

if not ROOT.is_dir():
    raise SystemExit(f"error: repository root does not exist: {ROOT}")

EXCLUDED_DIRS = {
    ".git",
    ".license-backups",
    "target",
    "node_modules",
    "dist",
    "build",
    "vendor",
    "vendors",
    "third_party",
    "third-party",
    "generated",
    ".next",
    ".cache",
    "coverage",
}

DOCS = {
    "LICENSE": 'SeaLobsta is dual-licensed under either of the following licenses, at your option:\n\n* MIT License — see `LICENSE-MIT`\n* Apache License, Version 2.0 — see `LICENSE-APACHE`\n\nSPDX-License-Identifier: MIT OR Apache-2.0\n\nUnless a file, directory, dependency, dataset, model, fixture, asset, or other\ncomponent states otherwise, first-party SeaLobsta source code is offered under\nthis dual-license choice. Third-party components remain subject to their own\nlicenses, notices, and terms.\n\n`NOTICE` and `DISCLAIMER.md` provide attribution and important project-risk\ninformation. They are informational and do not modify or add restrictions to\nthe MIT License or Apache License 2.0.\n',
    "LICENSE-MIT": 'MIT License\n\nCopyright (c) 2026 Stevan White\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software and associated documentation files (the "Software"), to deal\nin the Software without restriction, including without limitation the rights\nto use, copy, modify, merge, publish, distribute, sublicense, and/or sell\ncopies of the Software, and to permit persons to whom the Software is\nfurnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all\ncopies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\nIMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\nFITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\nAUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\nLIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\nOUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\nSOFTWARE.\n',
    "LICENSE-APACHE": '\n                                 Apache License\n                           Version 2.0, January 2004\n                        http://www.apache.org/licenses/\n\n   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION\n\n   1. Definitions.\n\n      "License" shall mean the terms and conditions for use, reproduction,\n      and distribution as defined by Sections 1 through 9 of this document.\n\n      "Licensor" shall mean the copyright owner or entity authorized by\n      the copyright owner that is granting the License.\n\n      "Legal Entity" shall mean the union of the acting entity and all\n      other entities that control, are controlled by, or are under common\n      control with that entity. For the purposes of this definition,\n      "control" means (i) the power, direct or indirect, to cause the\n      direction or management of such entity, whether by contract or\n      otherwise, or (ii) ownership of fifty percent (50%) or more of the\n      outstanding shares, or (iii) beneficial ownership of such entity.\n\n      "You" (or "Your") shall mean an individual or Legal Entity\n      exercising permissions granted by this License.\n\n      "Source" form shall mean the preferred form for making modifications,\n      including but not limited to software source code, documentation\n      source, and configuration files.\n\n      "Object" form shall mean any form resulting from mechanical\n      transformation or translation of a Source form, including but\n      not limited to compiled object code, generated documentation,\n      and conversions to other media types.\n\n      "Work" shall mean the work of authorship, whether in Source or\n      Object form, made available under the License, as indicated by a\n      copyright notice that is included in or attached to the work\n      (an example is provided in the Appendix below).\n\n      "Derivative Works" shall mean any work, whether in Source or Object\n      form, that is based on (or derived from) the Work and for which the\n      editorial revisions, annotations, elaborations, or other modifications\n      represent, as a whole, an original work of authorship. For the purposes\n      of this License, Derivative Works shall not include works that remain\n      separable from, or merely link (or bind by name) to the interfaces of,\n      the Work and Derivative Works thereof.\n\n      "Contribution" shall mean any work of authorship, including\n      the original version of the Work and any modifications or additions\n      to that Work or Derivative Works thereof, that is intentionally\n      submitted to Licensor for inclusion in the Work by the copyright owner\n      or by an individual or Legal Entity authorized to submit on behalf of\n      the copyright owner. For the purposes of this definition, "submitted"\n      means any form of electronic, verbal, or written communication sent\n      to the Licensor or its representatives, including but not limited to\n      communication on electronic mailing lists, source code control systems,\n      and issue tracking systems that are managed by, or on behalf of, the\n      Licensor for the purpose of discussing and improving the Work, but\n      excluding communication that is conspicuously marked or otherwise\n      designated in writing by the copyright owner as "Not a Contribution."\n\n      "Contributor" shall mean Licensor and any individual or Legal Entity\n      on behalf of whom a Contribution has been received by Licensor and\n      subsequently incorporated within the Work.\n\n   2. Grant of Copyright License. Subject to the terms and conditions of\n      this License, each Contributor hereby grants to You a perpetual,\n      worldwide, non-exclusive, no-charge, royalty-free, irrevocable\n      copyright license to reproduce, prepare Derivative Works of,\n      publicly display, publicly perform, sublicense, and distribute the\n      Work and such Derivative Works in Source or Object form.\n\n   3. Grant of Patent License. Subject to the terms and conditions of\n      this License, each Contributor hereby grants to You a perpetual,\n      worldwide, non-exclusive, no-charge, royalty-free, irrevocable\n      (except as stated in this section) patent license to make, have made,\n      use, offer to sell, sell, import, and otherwise transfer the Work,\n      where such license applies only to those patent claims licensable\n      by such Contributor that are necessarily infringed by their\n      Contribution(s) alone or by combination of their Contribution(s)\n      with the Work to which such Contribution(s) was submitted. If You\n      institute patent litigation against any entity (including a\n      cross-claim or counterclaim in a lawsuit) alleging that the Work\n      or a Contribution incorporated within the Work constitutes direct\n      or contributory patent infringement, then any patent licenses\n      granted to You under this License for that Work shall terminate\n      as of the date such litigation is filed.\n\n   4. Redistribution. You may reproduce and distribute copies of the\n      Work or Derivative Works thereof in any medium, with or without\n      modifications, and in Source or Object form, provided that You\n      meet the following conditions:\n\n      (a) You must give any other recipients of the Work or\n          Derivative Works a copy of this License; and\n\n      (b) You must cause any modified files to carry prominent notices\n          stating that You changed the files; and\n\n      (c) You must retain, in the Source form of any Derivative Works\n          that You distribute, all copyright, patent, trademark, and\n          attribution notices from the Source form of the Work,\n          excluding those notices that do not pertain to any part of\n          the Derivative Works; and\n\n      (d) If the Work includes a "NOTICE" text file as part of its\n          distribution, then any Derivative Works that You distribute must\n          include a readable copy of the attribution notices contained\n          within such NOTICE file, excluding those notices that do not\n          pertain to any part of the Derivative Works, in at least one\n          of the following places: within a NOTICE text file distributed\n          as part of the Derivative Works; within the Source form or\n          documentation, if provided along with the Derivative Works; or,\n          within a display generated by the Derivative Works, if and\n          wherever such third-party notices normally appear. The contents\n          of the NOTICE file are for informational purposes only and\n          do not modify the License. You may add Your own attribution\n          notices within Derivative Works that You distribute, alongside\n          or as an addendum to the NOTICE text from the Work, provided\n          that such additional attribution notices cannot be construed\n          as modifying the License.\n\n      You may add Your own copyright statement to Your modifications and\n      may provide additional or different license terms and conditions\n      for use, reproduction, or distribution of Your modifications, or\n      for any such Derivative Works as a whole, provided Your use,\n      reproduction, and distribution of the Work otherwise complies with\n      the conditions stated in this License.\n\n   5. Submission of Contributions. Unless You explicitly state otherwise,\n      any Contribution intentionally submitted for inclusion in the Work\n      by You to the Licensor shall be under the terms and conditions of\n      this License, without any additional terms or conditions.\n      Notwithstanding the above, nothing herein shall supersede or modify\n      the terms of any separate license agreement you may have executed\n      with Licensor regarding such Contributions.\n\n   6. Trademarks. This License does not grant permission to use the trade\n      names, trademarks, service marks, or product names of the Licensor,\n      except as required for reasonable and customary use in describing the\n      origin of the Work and reproducing the content of the NOTICE file.\n\n   7. Disclaimer of Warranty. Unless required by applicable law or\n      agreed to in writing, Licensor provides the Work (and each\n      Contributor provides its Contributions) on an "AS IS" BASIS,\n      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or\n      implied, including, without limitation, any warranties or conditions\n      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A\n      PARTICULAR PURPOSE. You are solely responsible for determining the\n      appropriateness of using or redistributing the Work and assume any\n      risks associated with Your exercise of permissions under this License.\n\n   8. Limitation of Liability. In no event and under no legal theory,\n      whether in tort (including negligence), contract, or otherwise,\n      unless required by applicable law (such as deliberate and grossly\n      negligent acts) or agreed to in writing, shall any Contributor be\n      liable to You for damages, including any direct, indirect, special,\n      incidental, or consequential damages of any character arising as a\n      result of this License or out of the use or inability to use the\n      Work (including but not limited to damages for loss of goodwill,\n      work stoppage, computer failure or malfunction, or any and all\n      other commercial damages or losses), even if such Contributor\n      has been advised of the possibility of such damages.\n\n   9. Accepting Warranty or Additional Liability. While redistributing\n      the Work or Derivative Works thereof, You may choose to offer,\n      and charge a fee for, acceptance of support, warranty, indemnity,\n      or other liability obligations and/or rights consistent with this\n      License. However, in accepting such obligations, You may act only\n      on Your own behalf and on Your sole responsibility, not on behalf\n      of any other Contributor, and only if You agree to indemnify,\n      defend, and hold each Contributor harmless for any liability\n      incurred by, or claims asserted against, such Contributor by reason\n      of your accepting any such warranty or additional liability.\n\n   END OF TERMS AND CONDITIONS\n\n   APPENDIX: How to apply the Apache License to your work.\n\n      To apply the Apache License to your work, attach the following\n      boilerplate notice, with the fields enclosed by brackets "[]"\n      replaced with your own identifying information. (Don\'t include\n      the brackets!)  The text should be enclosed in the appropriate\n      comment syntax for the file format. We also recommend that a\n      file or class name and description of purpose be included on the\n      same "printed page" as the copyright notice for easier\n      identification within third-party archives.\n\n   Copyright [yyyy] [name of copyright owner]\n\n   Licensed under the Apache License, Version 2.0 (the "License");\n   you may not use this file except in compliance with the License.\n   You may obtain a copy of the License at\n\n       http://www.apache.org/licenses/LICENSE-2.0\n\n   Unless required by applicable law or agreed to in writing, software\n   distributed under the License is distributed on an "AS IS" BASIS,\n   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.\n   See the License for the specific language governing permissions and\n   limitations under the License.\n',
    "NOTICE": 'SeaLobsta\nFormerly known as HoodRunner\nCopyright (c) 2026 Stevan White\nSPDX-License-Identifier: MIT OR Apache-2.0\n\nPROJECT STATUS\n\nSeaLobsta is a paused, experimental software project. It was developed as a\nmodular Rust research system for offline analysis, simulation, paper trading,\nrecord/replay, auditing, strategy experimentation, and related algorithmic-\ntrading research. Its inclusion in this repository does not represent a claim\nthat it is production-ready, safe for live trading, complete, maintained, or\nsuitable for any particular purpose.\n\nCREATORSHIP AND HUMAN RESPONSIBILITY\n\nSeaLobsta was conceived, initiated, directed, architected, assembled,\nintegrated, tested, reviewed, and maintained under the leadership of Stevan\nWhite.\n\nStevan White is the project creator, principal human author, designer,\nmaintainer, integrator, and final decision-maker. Project direction, feature\nselection, acceptance or rejection of generated material, testing decisions,\nintegration, publication, and repository maintenance remained human\nresponsibilities.\n\nAI-ASSISTED DEVELOPMENT DISCLOSURE\n\nThis project was created with extensive AI assistance. Much of the source code\nand documentation was written, drafted, or generated by ChatGPT, provided by\nOpenAI, under human direction. ChatGPT supplied the overwhelming majority of\nthe AI-assisted development support, including assistance with software\ndrafting, implementation planning, code generation, debugging, review,\ndocumentation, test design, architectural analysis, and refinement.\n\nGrok, provided by xAI, and Gemini, provided by Google, supplied smaller and\nmore limited amounts of additional assistance.\n\nAI-generated output was development input. It may have been accepted,\nmodified, combined, tested, rejected, or rewritten. AI-assisted material may\ncontain defects, insecure patterns, incorrect assumptions, fabricated details,\nor other errors. The human maintainer retained final responsibility for\nproject direction, integration, testing, and publication.\n\nOpenAI, xAI, Google, and their respective products or services are not\ncopyright owners, maintainers, sponsors, certifiers, brokers, advisers,\nguarantors, or endorsers of SeaLobsta merely because their tools assisted with\ndevelopment. No AI provider has reviewed, certified, guaranteed, sponsored, or\nendorsed this project.\n\nTHIRD-PARTY MATERIAL\n\nThird-party libraries, dependencies, copied or adapted material, datasets,\nmarket data, fixtures, models, assets, and tools remain subject to their own\nlicenses, notices, permissions, and terms. This NOTICE does not relicense\nthird-party material.\n\nLICENSE RELATIONSHIP\n\nThis NOTICE is informational and attributional. It does not modify, narrow,\nexpand, or add restrictions to the MIT License or the Apache License, Version\n2.0. See `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`, and `DISCLAIMER.md`.\n',
    "DISCLAIMER.md": "# SeaLobsta Disclaimer\n\n## Read This Before Using the Software\n\nSeaLobsta (formerly known as HoodRunner) is paused, experimental software. It\nis provided for research, education, simulation, paper trading, testing,\nanalysis, software development, and entertainment purposes only.\n\n**SeaLobsta is not financial, investment, trading, tax, legal, accounting,\nbrokerage, regulatory, or fiduciary advice. It does not recommend that anyone\nbuy, sell, hold, short, trade, or otherwise transact in any security,\ncommodity, cryptocurrency, derivative, currency, token, or other asset.**\n\nUse of this repository is entirely at the user's own risk.\n\n## 1. Experimental and Paused Status\n\nDevelopment is paused for the time being. The project may be incomplete,\noutdated, abandoned, incompatible with current dependencies or services, and\nunsuitable for production use. Features described in source code, comments,\nissues, notes, screenshots, demonstrations, blueprints, reports, or\ndocumentation may be partial, deferred, disabled, simulated, untested, or no\nlonger functional.\n\nThe software has not necessarily received independent security review,\nfinancial-model validation, regulatory review, penetration testing, formal\nverification, or production hardening. Tests and demonstrations establish only\nwhat occurred under the particular conditions tested; they do not prove\ncorrectness, safety, security, profitability, or fitness under other\nconditions.\n\n## 2. Software Provided “AS IS” and “AS AVAILABLE”\n\nTo the maximum extent permitted by applicable law, SeaLobsta and all associated\nsource code, binaries, examples, models, strategies, configurations, reports,\ndocumentation, data transformations, interfaces, and outputs are provided\n**“AS IS” and “AS AVAILABLE,” with all faults and without guarantees.**\n\nNo express, implied, statutory, or other warranty is made, including any\nwarranty of title, noninfringement, merchantability, fitness for a particular\npurpose, accuracy, correctness, completeness, security, availability,\nreliability, compatibility, performance, profitability, regulatory\ncompliance, or freedom from defects.\n\nThere is no guarantee that the software will operate without interruption,\nerror, vulnerability, data loss, stale information, race conditions, duplicate\nactions, incorrect calculations, or unexpected behavior.\n\n## 3. No Guarantee of Profits or Performance\n\nThere is no guarantee of:\n\n- profits, returns, income, win rate, alpha, or risk-adjusted performance;\n- preservation of capital or limitation of losses;\n- maximum drawdown, volatility, or exposure;\n- execution quality, order acceptance, fills, fill prices, or cancellation;\n- spread, slippage, latency, liquidity, or market impact;\n- market-data accuracy, freshness, completeness, or continuity;\n- broker, exchange, API, network, or service availability;\n- position, cash, fee, tax, or accounting accuracy;\n- legal, tax, contractual, or regulatory compliance; or\n- future maintenance, compatibility, or performance.\n\nAny claim, label, score, ranking, signal, pattern, target, probability,\nconfidence value, forecast, “profit floor,” strategy preset, target cone, risk\nmetric, or other output is experimental and may be wrong, misleading, stale,\noverfit, incomplete, or based on invalid assumptions.\n\n## 4. Simulations, Backtests, Replay, and Paper Trading\n\nPast simulated, paper, replayed, backtested, synthetic, or historical results\ndo not predict future results. Hypothetical performance has inherent\nlimitations and may differ materially from live performance.\n\nSynthetic and paper-trading fills are not equivalent to live execution.\nBacktests, simulations, and replays may contain or be affected by:\n\n- overfitting and parameter selection bias;\n- look-ahead bias and data leakage;\n- survivorship, selection, and publication bias;\n- incomplete, revised, corrupted, or incorrectly timestamped data;\n- unrealistic fill assumptions;\n- omitted or inaccurate fees, commissions, spreads, slippage, latency,\n  borrowing costs, funding costs, taxes, liquidity limits, and market impact;\n- incorrect corporate-action, split, dividend, or symbol handling;\n- modeling errors and implementation defects; and\n- market regimes or conditions not represented in the tested data.\n\nA profitable historical or simulated run is not evidence that the same\nstrategy will be profitable, executable, lawful, or safe in live markets.\n\n## 5. Risk of Financial and Other Loss\n\nTrading and investing involve substantial risk. Live use of experimental\nsoftware can result in partial or total loss of capital and may create losses\ngreater than the amount initially committed where leverage, margin, short\npositions, derivatives, or other obligations are involved.\n\nDefects or failures may cause, among other things:\n\n- orders at unintended prices or quantities;\n- duplicate, delayed, rejected, or missing orders;\n- missed or ineffective cancellations;\n- stale-data or malformed-data decisions;\n- unexpected positions, exposure, leverage, or concentration;\n- failures to enforce limits or shutdown conditions;\n- incorrect balances, profit-and-loss figures, or reconciliations;\n- loss, disclosure, or corruption of credentials or data;\n- broker, exchange, API, network, clock, storage, or connection failures;\n- tax liabilities, contractual disputes, or regulatory consequences; and\n- consequential, incidental, indirect, special, exemplary, or other losses.\n\nTo the maximum extent permitted by applicable law, Stevan White, contributors,\nmaintainers, and AI providers are not responsible or liable for trading losses,\ninvestment losses, lost profits, lost opportunities, lost or corrupted data,\nbusiness interruption, tax consequences, regulatory consequences, claims by\nthird parties, or any other damages arising from or related to the software or\nits use, inability to use, modification, distribution, or outputs.\n\n## 6. Risk Controls Can Fail\n\nStop-losses, position limits, exposure limits, guardrails, approval prompts,\nkill switches, automated shutdowns, throttles, circuit breakers, alerts, and\nother controls can fail, be bypassed, trigger late, use stale data, or operate\ndifferently than expected. No control can guarantee prevention or limitation\nof loss.\n\nA graphical user interface, status display, log, report, or “success” message\ndoes not prove that an order, cancellation, risk check, broker action,\nsettlement, or reconciliation occurred correctly.\n\n## 7. Live Trading and External Integrations\n\nThe project was principally oriented toward research, offline analysis,\nrecord/replay, simulation, and paper trading. The presence of broker, exchange,\nmarket-data, Robinhood, Solana, cryptocurrency, or other adapter names,\ninterfaces, stubs, environment variables, or reserved modules does not mean\nthat those integrations are complete, supported, approved, authorized, or safe\nfor live use.\n\nExternal services may change or discontinue APIs, authentication rules, rate\nlimits, contracts, fees, data formats, or access without notice. Users are\nsolely responsible for complying with broker agreements, exchange rules, API\nterms, data licenses, securities and commodities laws, tax obligations, and\nall other applicable requirements.\n\nNo maintainer, contributor, or AI provider is acting as the user's broker,\ninvestment adviser, commodity trading adviser, fiduciary, accountant, lawyer,\ntax professional, or other financial professional.\n\n## 8. User Responsibilities\n\nBefore considering any real-money use, a user should independently obtain and\ncomplete, as applicable:\n\n- professional financial, legal, tax, accounting, and regulatory advice;\n- independent code, architecture, and security review;\n- broker-contract and API-term review;\n- strategy and financial-model validation;\n- risk-limit and failure-mode validation;\n- extensive testing with representative data;\n- prolonged paper trading and independent reconciliation;\n- a small, controlled, supervised rollout;\n- secure credential and secret management;\n- monitoring, alerting, audit logs, and emergency shutdown procedures; and\n- a tested recovery, rollback, and incident-response plan.\n\nUsers must verify every output and remain responsible for all decisions,\norders, accounts, credentials, configurations, deployments, and consequences.\nDo not rely on SeaLobsta as the sole source of market data, risk measurement,\nposition truth, accounting truth, compliance evidence, or operational control.\n\n## 9. AI-Assisted Code and Documentation\n\nMuch of the source code and documentation was written, drafted, or generated\nby ChatGPT under human direction. Grok and Gemini provided smaller amounts of\nadditional assistance. AI-assisted material may contain subtle bugs, security\nvulnerabilities, unsafe assumptions, fabricated APIs, incorrect financial\nlogic, misleading explanations, or inconsistencies that tests do not reveal.\n\nAI assistance is not certification, auditing, validation, sponsorship, or\nendorsement. Users must independently inspect, test, and validate the exact\nversion and configuration they use.\n\n## 10. Notes, Blueprints, and Experimental Results\n\nProject notes, issue discussions, strategy ideas, pattern descriptions,\nreports, rankings, screenshots, target cones, profit-floor settings,\nsimulations, demonstrations, and prior run results are experimental development\nmaterials. They are not promises of profitability, validated investment\nstrategies, recommendations, guaranteed market signals, or proof of future\nperformance.\n\nStatements about planned, deferred, or possible functionality are not\ncommitments that such functionality exists or will be completed.\n\n## 11. Third-Party Components and Data\n\nDependencies, external services, market data, datasets, models, fixtures,\nassets, and other third-party components may contain defects and remain subject\nto their own licenses, contracts, restrictions, availability, accuracy, and\nrisks. Their inclusion does not imply endorsement, authorization, or warranty.\n\nUsers are responsible for confirming that they have all rights and permissions\nneeded to access, process, store, reproduce, or redistribute third-party data\nor materials.\n\n## 12. License Relationship and Applicable Law\n\nThis disclaimer supplies risk information and does not modify or add\nrestrictions to the MIT License or Apache License, Version 2.0. If any\nstatement in this file conflicts with an applicable open-source license, the\nlicense controls with respect to rights granted under that license.\n\nSome jurisdictions do not allow certain warranty exclusions or liability\nlimitations, so some provisions may not apply in full. Nothing in this\ndisclaimer excludes or limits liability that cannot lawfully be excluded or\nlimited.\n\nSee `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`, and `NOTICE`.\n",
}
README_BANNER = '<!-- SEALOBSTA-STATUS-NOTICE:START -->\n> [!CAUTION]\n> ## Development paused — experimental software\n>\n> Active development of **SeaLobsta** is paused for the time being. This\n> repository is preserved as an experimental research project and may be\n> incomplete, outdated, unmaintained, insecure, or unsuitable for production.\n>\n> SeaLobsta is intended for research, education, simulation, paper trading,\n> replay, testing, analysis, and entertainment only. **It is not financial,\n> investment, trading, tax, legal, accounting, brokerage, or fiduciary advice.**\n> It provides no guarantee of profits, performance, correctness, availability,\n> security, or protection from loss. The software is provided **AS IS** and\n> **AS AVAILABLE**, and use is entirely at your own risk.\n>\n> Much of the source code and documentation was written or generated by\n> **ChatGPT**, provided by OpenAI, under the direction, testing, integration,\n> and final decision-making of project creator **Stevan White**. Smaller amounts\n> of assistance were provided by Grok and Gemini. No AI provider certifies,\n> sponsors, guarantees, or endorses this project.\n>\n> Read [`DISCLAIMER.md`](DISCLAIMER.md), [`NOTICE`](NOTICE), and\n> [`LICENSE`](LICENSE) before using or distributing the software.\n<!-- SEALOBSTA-STATUS-NOTICE:END -->\n'
START_MARKER = "<!-- SEALOBSTA-STATUS-NOTICE:START -->"
END_MARKER = "<!-- SEALOBSTA-STATUS-NOTICE:END -->"

actions: List[Tuple[str, Path]] = []
warnings: List[str] = []
backup_root: Optional[Path] = None
backed_up: Set[Path] = set()


def rel(path: Path) -> str:
    try:
        return str(path.resolve().relative_to(ROOT))
    except ValueError:
        return str(path)


def is_excluded(path: Path) -> bool:
    try:
        parts = path.resolve().relative_to(ROOT).parts
    except ValueError:
        return True
    return any(part in EXCLUDED_DIRS for part in parts)


def ensure_backup(path: Path) -> None:
    global backup_root
    if not APPLY or not path.exists() or path in backed_up:
        return
    if backup_root is None:
        stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
        backup_root = ROOT / ".license-backups" / stamp
    destination = backup_root / path.resolve().relative_to(ROOT)
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(path, destination)
    backed_up.add(path)


def normalized(text: str) -> str:
    return text.rstrip() + "\n"


def write_text(path: Path, content: str, action_kind: str = "write") -> bool:
    content = normalized(content)
    old = path.read_text(encoding="utf-8") if path.exists() else None
    if old == content:
        return False
    kind = "create" if old is None else "update"
    actions.append((f"{action_kind}:{kind}", path))
    if APPLY:
        ensure_backup(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    return True


def find_readme() -> Path:
    preferred = ROOT / "README.md"
    if preferred.exists():
        return preferred
    for child in ROOT.iterdir():
        if child.is_file() and child.name.lower() == "readme.md":
            return child
    return preferred


def patch_readme() -> None:
    path = find_readme()
    old = path.read_text(encoding="utf-8") if path.exists() else ""
    if START_MARKER in old and END_MARKER in old:
        pattern = re.compile(
            re.escape(START_MARKER) + r".*?" + re.escape(END_MARKER) + r"\n*",
            flags=re.DOTALL,
        )
        new = pattern.sub(normalized(README_BANNER) + "\n", old, count=1)
    else:
        new = normalized(README_BANNER) + ("\n" + old.lstrip("\ufeff") if old else "")
    write_text(path, new, "readme")


def cargo_package_manifests() -> List[Path]:
    root_manifest = ROOT / "Cargo.toml"
    manifests: Set[Path] = set()

    if root_manifest.exists() and shutil.which("cargo"):
        try:
            proc = subprocess.run(
                ["cargo", "metadata", "--no-deps", "--format-version", "1"],
                cwd=ROOT,
                check=True,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            metadata = json.loads(proc.stdout)
            members = set(metadata.get("workspace_members", []))
            for package in metadata.get("packages", []):
                manifest = Path(package["manifest_path"]).resolve()
                if (
                    package.get("id") in members
                    and package.get("source") is None
                    and not is_excluded(manifest)
                ):
                    manifests.add(manifest)
        except Exception as exc:
            warnings.append(f"cargo metadata discovery failed; using filesystem fallback: {exc}")

    if not manifests:
        for path in ROOT.rglob("Cargo.toml"):
            if is_excluded(path):
                continue
            try:
                manifest_text = path.read_text(encoding="utf-8")
            except Exception as exc:
                warnings.append(f"skipping unreadable Cargo manifest {rel(path)}: {exc}")
                continue
            if has_cargo_package_table(manifest_text):
                manifests.add(path.resolve())

    return sorted(manifests)


def npm_package_manifests() -> List[Path]:
    manifests: List[Path] = []
    for path in ROOT.rglob("package.json"):
        if is_excluded(path):
            continue
        try:
            parsed = json.loads(path.read_text(encoding="utf-8"))
        except Exception as exc:
            warnings.append(f"skipping invalid JSON {rel(path)}: {exc}")
            continue
        if isinstance(parsed, dict) and isinstance(parsed.get("name"), str):
            manifests.append(path.resolve())
    return sorted(set(manifests))


def section_bounds(lines: List[str], section_name: str) -> Optional[Tuple[int, int]]:
    header_re = re.compile(r"^\s*\[" + re.escape(section_name) + r"\]\s*(?:#.*)?$")
    any_header_re = re.compile(r"^\s*\[.*\]\s*(?:#.*)?$")
    start = None
    for i, line in enumerate(lines):
        if header_re.match(line):
            start = i
            break
    if start is None:
        return None
    end = len(lines)
    for i in range(start + 1, len(lines)):
        if any_header_re.match(lines[i]):
            end = i
            break
    return start, end


def update_cargo_manifest(path: Path) -> None:
    original = path.read_text(encoding="utf-8")
    if not has_cargo_package_table(original):
        return

    lines = original.splitlines()
    bounds = section_bounds(lines, "package")
    if bounds is None:
        warnings.append(f"could not locate [package] in {rel(path)}")
        return
    start, end = bounds
    body = lines[start + 1 : end]

    license_re = re.compile(r"^\s*(?:license|license-file|license\.workspace)\s*=")
    author_re = re.compile(r"^\s*(?:authors|authors\.workspace)\s*=")
    version_re = re.compile(r"^\s*version\s*=")

    new_body: List[str] = []
    license_insert_at: Optional[int] = None
    saw_author = False

    for line in body:
        if license_re.match(line):
            if license_insert_at is None:
                license_insert_at = len(new_body)
            continue
        if author_re.match(line):
            saw_author = True
        new_body.append(line)

    if license_insert_at is None:
        license_insert_at = 0
        for i, line in enumerate(new_body):
            if version_re.match(line):
                license_insert_at = i + 1
                break

    new_body.insert(license_insert_at, 'license = "MIT OR Apache-2.0"')

    if not saw_author:
        insert_at = license_insert_at + 1
        new_body.insert(insert_at, 'authors = ["Stevan White"]')

    new_lines = lines[: start + 1] + new_body + lines[end:]
    updated = "\n".join(new_lines) + ("\n" if original.endswith("\n") else "")

    # Cargo metadata is run after all planned/applied changes when Cargo is
    # available. Avoiding an embedded TOML parser keeps this installer
    # compatible with older macOS Python installations.
    write_text(path, updated, "cargo-manifest")


def update_npm_manifest(path: Path) -> None:
    original = path.read_text(encoding="utf-8")
    try:
        data = json.loads(original)
    except Exception as exc:
        warnings.append(f"not modifying invalid JSON {rel(path)}: {exc}")
        return
    if not isinstance(data, dict):
        warnings.append(f"not modifying non-object JSON {rel(path)}")
        return

    data["license"] = "MIT OR Apache-2.0"
    if "author" not in data or data["author"] in (None, "", []):
        data["author"] = "Stevan White"

    updated = json.dumps(data, indent=2, ensure_ascii=False) + "\n"
    try:
        json.loads(updated)
    except Exception as exc:
        warnings.append(f"planned JSON update failed validation for {rel(path)}: {exc}")
        return

    write_text(path, updated, "npm-manifest")


def update_gitignore() -> None:
    path = ROOT / ".gitignore"
    old = path.read_text(encoding="utf-8") if path.exists() else ""
    entry = ".license-backups/"
    existing = {line.strip() for line in old.splitlines()}
    if entry in existing:
        return
    addition = (
        ("\n" if old and not old.endswith("\n") else "")
        + ("\n" if old else "")
        + "# Local backups created by scripts/install_sealobsta_legal.sh\n"
        + entry
        + "\n"
    )
    write_text(path, old + addition, "gitignore")


cargo_manifests = cargo_package_manifests()
npm_manifests = npm_package_manifests()
package_roots = {path.parent for path in cargo_manifests + npm_manifests}
document_roots = sorted({ROOT, *package_roots})

patch_readme()
update_gitignore()

for directory in document_roots:
    if is_excluded(directory):
        continue
    for filename, content in DOCS.items():
        write_text(directory / filename, content, "legal-doc")

for manifest in cargo_manifests:
    update_cargo_manifest(manifest)

for manifest in npm_manifests:
    update_npm_manifest(manifest)

if APPLY and (ROOT / "Cargo.toml").exists() and shutil.which("cargo"):
    try:
        subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=ROOT,
            check=True,
            text=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
    except subprocess.CalledProcessError as exc:
        warnings.append(
            "post-apply cargo metadata validation failed: "
            + exc.stderr.strip().replace("\n", " ")
        )

print(f"SeaLobsta legal installer — mode: {MODE}")
print(f"Repository: {ROOT}")
print(f"Cargo packages discovered: {len(cargo_manifests)}")
print(f"npm packages discovered: {len(npm_manifests)}")
print(f"Document roots: {len(document_roots)}")
print()

if actions:
    for kind, path in actions:
        print(f"[{kind}] {rel(path)}")
else:
    print("No changes required. The repository already matches the requested state.")

if backup_root is not None:
    print()
    print(f"Backups: {rel(backup_root)}")

if warnings:
    print()
    print("Warnings:")
    for warning in warnings:
        print(f"  - {warning}")

print()
if APPLY:
    print(f"Applied {len(actions)} change(s).")
else:
    print(f"Dry run only: {len(actions)} change(s) would be made.")
    print("Re-run with --apply to write them.")
PY
