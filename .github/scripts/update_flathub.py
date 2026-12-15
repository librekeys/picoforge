"""Prepare and submit a Flathub update from a published PicoForge release."""

import argparse
import json
import os
import re
import shutil
import subprocess
import venv
from pathlib import Path
from tempfile import TemporaryDirectory


MANIFEST = "in.suyogtandel.picoforge.json"
CARGO_SOURCES = "cargo-sources.json"


def generate_cargo_sources(lockfile: Path, generator: Path) -> None:
    with TemporaryDirectory() as directory:
        workspace = Path(directory)
        env_dir = workspace / "venv"
        venv.EnvBuilder(with_pip=True).create(env_dir)
        python = env_dir / "bin/python"
        subprocess.run(
            [
                python, "-m", "pip", "install", "--disable-pip-version-check",
                "aiohttp==3.14.5", "tomlkit==0.15.3",
            ],
            check=True,
        )
        sources = workspace / CARGO_SOURCES
        subprocess.run([python, generator, lockfile, "-o", sources], check=True)
        shutil.copyfile(sources, CARGO_SOURCES)


def prepare_update(source_dir: Path, generator: Path, version: str, release_sha: str) -> None:
    git = ["git", "-C", source_dir]
    tag = f"v{version}"
    tag_sha = subprocess.check_output(
        [*git, "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"], text=True
    ).strip()
    checkout_sha = subprocess.check_output([*git, "rev-parse", "HEAD"], text=True).strip()
    if tag_sha != release_sha or checkout_sha != release_sha:
        raise SystemExit(f"The {tag} tag and source checkout must both match {release_sha}.")

    path = Path(MANIFEST)
    data = json.loads(path.read_text())
    module = next(module for module in data["modules"] if module["name"] == "picoforge")
    source = next(
        source
        for source in module["sources"]
        if isinstance(source, dict)
        and source.get("url") == "https://github.com/librekeys/picoforge.git"
    )
    current_tag = source["tag"]
    current_version = tuple(map(int, current_tag.removeprefix("v").split(".")))
    release_version = tuple(map(int, version.split(".")))
    if current_version == release_version and source["commit"] != release_sha:
        raise SystemExit(f"Flathub already pins {current_tag} to a different commit.")
    if current_version >= release_version:
        print(f"Flathub already pins {current_tag}; no update needed for {tag}.")
        return

    generate_cargo_sources(source_dir / "Cargo.lock", generator)
    source["tag"] = tag
    source["commit"] = release_sha
    path.write_text(json.dumps(data, indent=4, ensure_ascii=False) + "\n")


def packaging_differs(*refs: str) -> bool:
    diff = subprocess.run(["git", "diff", "--quiet", *refs, "--", MANIFEST, CARGO_SOURCES])
    if diff.returncode == 1:
        return True
    diff.check_returncode()
    return False


def open_pull_request(repository: str, version: str, release_sha: str) -> None:
    if not packaging_differs():
        return
    if not os.environ.get("GH_TOKEN"):
        raise SystemExit(
            "Set the FLATHUB_TOKEN repository secret to a maintainer token with Flathub access."
        )

    branch = f"update/{version}"
    pull_requests = json.loads(
        subprocess.check_output(
            [
                "gh", "pr", "list", "--repo", repository, "--base", "master",
                "--head", branch, "--state", "all", "--json", "url,headRepositoryOwner",
            ],
            text=True,
        )
    )
    owner = repository.split("/", 1)[0]
    for pull_request in pull_requests:
        if (pull_request.get("headRepositoryOwner") or {}).get("login") == owner:
            print(f"Flathub PR already exists: {pull_request['url']}")
            return

    remote_branch = f"refs/remotes/origin/{branch}"
    title = f"update: picoforge to v{version}"
    ref = subprocess.run(["git", "show-ref", "--verify", "--quiet", remote_branch])
    if ref.returncode == 1:
        subprocess.run(["git", "add", "--", MANIFEST, CARGO_SOURCES], check=True)
        subprocess.run(
            [
                "git",
                "-c", "user.name=github-actions[bot]",
                "-c", "user.email=41898282+github-actions[bot]@users.noreply.github.com",
                "commit", "-m", title,
            ],
            check=True,
        )
        subprocess.run(["gh", "auth", "setup-git", "--hostname", "github.com"], check=True)
        subprocess.run(["git", "push", "origin", f"HEAD:refs/heads/{branch}"], check=True)
    else:
        ref.check_returncode()
        if packaging_differs(remote_branch):
            raise SystemExit(f"Flathub branch {branch} already exists with different packaging files.")

    url = f"https://github.com/{os.environ['GITHUB_REPOSITORY']}/releases/tag/v{version}"
    body = f"Update to {url} ({release_sha}) and regenerate offline Cargo sources from its lockfile."
    subprocess.run(
        [
            "gh", "pr", "create", "--repo", repository, "--base", "master",
            "--head", branch, "--title", title, "--body", body,
        ],
        check=True,
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare = commands.add_parser("prepare")
    prepare.add_argument("source_dir", type=Path)
    prepare.add_argument("generator", type=Path)
    commands.add_parser("open-pr")
    args = parser.parse_args()

    version = os.environ["RELEASE_VERSION"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise SystemExit(f"Expected a stable PicoForge release version, got: {version}")
    release_sha = os.environ["RELEASE_SHA"]
    if args.command == "prepare":
        prepare_update(args.source_dir, args.generator, version, release_sha)
    else:
        open_pull_request(os.environ["FLATHUB_REPOSITORY"], version, release_sha)


if __name__ == "__main__":
    main()
