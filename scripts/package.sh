#!/usr/bin/env bash
set -euo pipefail

# 《仙盟斩道》全 Rust 一键发布打包脚本（Native 服务端/客户端 + Browser WASM + 程序化蓝图包）
#
# 用法：
#   ./scripts/package.sh                 # 默认离线构建（适合无外网环境 / CI）
#   ./scripts/package.sh --online        # 允许联网自动安装缺失的 wasm32 target 或 trunk
#   ./scripts/package.sh --version v0.1.0

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="v0.1.0"
OFFLINE_FLAG="--offline"
ALLOW_ONLINE="0"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --online)
      OFFLINE_FLAG=""
      ALLOW_ONLINE="1"
      shift
      ;;
    --version)
      VERSION="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: $0 [--online] [--version v0.1.0]"
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

ARCH="$(uname -m)"
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
PKG_NAME="xianmeng-zhandao-${VERSION}-${OS}-${ARCH}"
STAGE_ROOT="${ROOT_DIR}/dist/release"
STAGE_DIR="${STAGE_ROOT}/${PKG_NAME}"
TARBALL="${STAGE_ROOT}/${PKG_NAME}.tar.gz"

echo "======================================================================"
echo "  《仙盟斩道》纯 Rust 一键打包 (${PKG_NAME})"
echo "======================================================================"

# [1/5] xianforge 资产全量校验与程序化蓝图自检
echo "[1/5] Building xianforge-studio & validating all procedural blueprints..."
cargo build --release ${OFFLINE_FLAG} --manifest-path "${ROOT_DIR}/Cargo.toml" -p xianforge-studio --bin xianforge
"${ROOT_DIR}/target/release/xianforge" validate all

# [2/5] Native Release 二进制构建
echo "[2/5] Building Native Release binaries (game-server, game-client, xianmeng-cli, sim-bench, agent-fleet)..."
cargo build --release ${OFFLINE_FLAG} \
  --manifest-path "${ROOT_DIR}/Cargo.toml" \
  -p game-server \
  -p game-client \
  -p xianmeng-cli \
  -p sim-bench \
  -p agent-fleet

# [3/5] 检测/准备 WASM 工具链并构建浏览器 WASM + <100 KB 压缩蓝图包
echo "[3/5] Checking wasm32-unknown-unknown & trunk/wasm toolchain and building Browser WASM bundle..."
if ! rustup target list --installed | grep -qx "wasm32-unknown-unknown"; then
  if [[ "${ALLOW_ONLINE}" == "1" ]]; then
    echo "      Installing wasm32-unknown-unknown target via rustup..."
    rustup target add wasm32-unknown-unknown
  else
    echo "ERROR: wasm32-unknown-unknown target not installed. Run 'rustup target add wasm32-unknown-unknown' or pass --online." >&2
    exit 1
  fi
fi

if command -v trunk >/dev/null 2>&1; then
  echo "      trunk detected: $(trunk --version); building via web-client/Trunk.toml + blueprint bundle..."
  (cd "${ROOT_DIR}/web-client" && trunk build --release --dist "${ROOT_DIR}/web-client/dist")
else
  echo "      trunk not installed (optional; install via 'cargo install trunk'); running zero-dependency pure-Rust web-client/build_wasm.sh..."
  if [[ "${ALLOW_ONLINE}" == "1" ]]; then
    echo "      (Tip: run 'cargo install trunk wasm-bindgen-cli' to enable automated Trunk live-reload.)"
  fi
fi

# Always run build_wasm.sh so wasm-release binary + <100 KiB gzip blueprints.bundle.json.gz + budget gates are guaranteed!
bash "${ROOT_DIR}/web-client/build_wasm.sh"

# [4/5] 组装独立可解压部署目录（无外部依赖，直接包含 server.toml + web-client + assets + game-data + skills）
echo "[4/5] Staging self-contained release bundle at ${STAGE_DIR}..."
rm -rf "${STAGE_DIR}"
mkdir -p "${STAGE_DIR}"/{bin,web-client,assets,game-data,skills,docs,data,backups}

for bin in game-server game-client xianmeng-cli sim-bench agent-fleet; do
  cp "${ROOT_DIR}/target/release/${bin}" "${STAGE_DIR}/bin/${bin}"
  chmod +x "${STAGE_DIR}/bin/${bin}"
done

cp "${ROOT_DIR}/server.toml" "${STAGE_DIR}/server.toml"
cp -R "${ROOT_DIR}/web-client/dist/." "${STAGE_DIR}/web-client/"
cp -R "${ROOT_DIR}/assets/." "${STAGE_DIR}/assets/"
cp -R "${ROOT_DIR}/crates/game-data/data/." "${STAGE_DIR}/game-data/"
cp -R "${ROOT_DIR}/skills/." "${STAGE_DIR}/skills/"
cp "${ROOT_DIR}/docs/DEPLOYMENT.md" "${STAGE_DIR}/docs/DEPLOYMENT.md"
if [[ -f "${ROOT_DIR}/docs/sim_bench_report.md" ]]; then
  cp "${ROOT_DIR}/docs/sim_bench_report.md" "${STAGE_DIR}/docs/"
fi
if [[ -f "${ROOT_DIR}/docs/agent_ecosystem_acceptance_report.md" ]]; then
  cp "${ROOT_DIR}/docs/agent_ecosystem_acceptance_report.md" "${STAGE_DIR}/docs/"
fi

# 生成一键启动脚本 start-server.sh
cat > "${STAGE_DIR}/start-server.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${DIR}"
exec "${DIR}/bin/game-server" serve --config "${DIR}/server.toml" "$@"
EOF
chmod +x "${STAGE_DIR}/start-server.sh"

# 验证配置红线与校验和
"${STAGE_DIR}/bin/game-server" check-config --config "${STAGE_DIR}/server.toml"
(
  cd "${STAGE_DIR}"
  find bin web-client server.toml start-server.sh -type f | sort | xargs sha256sum > SHA256SUMS.txt
)

# [5/5] 打包 tar.gz 并汇报产物体积
echo "[5/5] Archiving ${TARBALL}..."
rm -f "${TARBALL}"
tar -czf "${TARBALL}" -C "${STAGE_ROOT}" "${PKG_NAME}"

TAR_SIZE="$(du -h "${TARBALL}" | awk '{print $1}')"
WASM_GZ_SIZE="$(du -h "${STAGE_DIR}/web-client/game_client.wasm.gz" | awk '{print $1}')"
BP_GZ_SIZE="$(du -h "${STAGE_DIR}/web-client/blueprints.bundle.json.gz" | awk '{print $1}')"

echo "======================================================================"
echo "  PACKAGING COMPLETE!"
echo "  Release Tarball  : ${TARBALL} (${TAR_SIZE})"
echo "  WASM (gzip)      : ${WASM_GZ_SIZE}  [budget < 3.00 MiB]"
echo "  Blueprints (gz)  : ${BP_GZ_SIZE}   [budget < 100 KiB]"
echo "  Quickstart       : tar -xzf ${TARBALL} && cd ${PKG_NAME} && ./start-server.sh"
echo "======================================================================"
