# The repository without build output, local state or agent folders, so a
# local edit there does not rebuild Ibis.
{ lib }:
lib.cleanSourceWith {
  src = ../.;
  filter =
    path: type:
    lib.cleanSourceFilter path type
    && !(builtins.elem (baseNameOf path) [
      ".local"
      ".claude"
      ".codex"
      ".agents"
      ".worktrees"
      ".github"
      "target"
      "node_modules"
      "dist"
      "result"
      "website"
      "nix"
      "flake.nix"
      "flake.lock"
    ]);
}
