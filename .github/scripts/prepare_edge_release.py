"""Describe the Edge release for the checked-out main commit."""

import os
import subprocess
import tomllib
from datetime import datetime, timezone
from pathlib import Path


def main() -> None:
    with Path("Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["package"]["version"]

    sha, timestamp = subprocess.check_output(
        ["git", "show", "-s", "--format=%H %ct", "HEAD"], text=True
    ).split()
    date = datetime.fromtimestamp(int(timestamp), timezone.utc)
    short_sha = sha[:7]
    tag = f"v{version}-edge.{date:%Y%m%d}.g{short_sha}"

    main_ref = "refs/heads/main"
    tag_ref = f"refs/tags/{tag}"
    peeled_tag = f"{tag_ref}^{{}}"
    remote_refs = subprocess.check_output(
        ["git", "ls-remote", "origin", main_ref, tag_ref, peeled_tag], text=True
    )
    refs = {ref: commit for commit, ref in map(str.split, remote_refs.splitlines())}
    if main_ref not in refs:
        raise SystemExit("origin/main was not found.")

    current = refs[main_ref] == sha
    if current:
        tag_sha = refs.get(peeled_tag, refs.get(tag_ref))
        if tag_sha is not None and tag_sha != sha:
            raise SystemExit(f"{tag} already points to another commit ({tag_sha}).")
    else:
        print(f"Skipping {tag}: {sha} is no longer the tip of main.")

    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        print(f"current={str(current).lower()}", file=output)
        print(f"sha={sha}", file=output)
        print(f"short_sha={short_sha}", file=output)
        print(f"package_version={version}", file=output)
        print(f"date={date:%Y-%m-%d}", file=output)
        print(f"tag={tag}", file=output)


if __name__ == "__main__":
    main()
