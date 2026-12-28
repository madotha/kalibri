#!/usr/bin/env bash
# The cargo and npm caches of the dev stack, saved to and restored from tar files, so GitHub's
# cache action can keep them between runs (.github/workflows/checks.yml). Not for developer
# machines: there the volumes simply stay.
#
#   scripts/ci-volumes.sh save <dir>       volume -> <dir>/<volume>.tar
#   scripts/ci-volumes.sh restore <dir>    <dir>/<volume>.tar -> volume (missing files are skipped)
#
# Each tar runs in the tool image that uses the volume, as root, without a network, with the
# volume mounted where deploy/compose.dev.yaml mounts it: a new volume starts with that folder's
# owner, as it does under compose. The volumes carry compose's labels, so compose takes them as
# its own. Needs Docker, jq and a .env (./dev makes one from .env.example).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

mode="${1:-}" dir="${2:-}"
[[ ( "$mode" == save || "$mode" == restore ) && -n "$dir" ]] \
  || { echo "usage: scripts/ci-volumes.sh save|restore <dir>" >&2; exit 2; }
# The project of ./dev in a plain clone (a worktree gets another one, but CI has none).
project="${COMPOSE_PROJECT_NAME:-kalibri-dev}"
images="$(docker compose --env-file .env -f deploy/compose.dev.yaml --profile tools config --format json \
  | jq -r '.services | "\(.rust.image) \(.node.image)"')"
read -r rust_image node_image <<<"$images"
mkdir -p "$dir"

# <volume> <image> <folder in the container>
for entry in "cargo-registry $rust_image /usr/local/cargo/registry" \
  "cargo-target $rust_image /cargo-target" \
  "node-modules $node_image /work/frontend/node_modules"; do
  read -r name image folder <<<"$entry"
  volume="${project}_$name"
  tar_file="$dir/$name.tar"
  if [[ "$mode" == restore ]]; then
    [[ -f "$tar_file" ]] || { echo "ci-volumes: no $name.tar, skipped"; continue; }
    docker volume inspect "$volume" >/dev/null 2>&1 || docker volume create \
      --label "com.docker.compose.project=$project" --label "com.docker.compose.volume=$name" \
      --label com.docker.compose.version="$(docker compose version --short)" "$volume" >/dev/null
    docker run --rm --network none -u root -v "$dir:/cache:ro" -v "$volume:$folder" \
      --entrypoint tar "$image" -xf "/cache/$name.tar" -C "$folder"
  else
    docker volume inspect "$volume" >/dev/null 2>&1 || { echo "ci-volumes: no volume $volume, skipped"; continue; }
    docker run --rm --network none -u root -v "$dir:/cache" -v "$volume:$folder" \
      --entrypoint tar "$image" -cf "/cache/$name.tar" -C "$folder" .
  fi
  echo "ci-volumes: $mode $name ($(du -sh "$tar_file" | cut -f1))"
done
