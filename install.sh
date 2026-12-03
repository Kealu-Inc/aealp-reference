#!/bin/sh
# The launcher of the installer of the AEALP skill. It holds no logic of its own: it finds the
# directory that holds it and starts the Rust installer, crates/aealp-install, there with its
# arguments. The directory is taken from $0 by parameter expansion, so that no tool of the system
# stands between the launcher and the repository. It must hold the launcher itself, and the
# launcher must not be a symbolic link: through a link, $0 names a directory that can be another
# repository's parent. A symbolic link to a directory is followed (pwd -P).
case $0 in
*/*) dir=${0%/*} ;;
*) dir=. ;;
esac
case $dir in
'') dir=/ ;;
esac
here=
if [ -f "$dir/install.sh" ] && [ ! -L "$0" ]; then
    here=$(CDPATH='' cd -- "$dir" && pwd -P) || here=
fi
if [ -z "$here" ]; then
    echo "install.sh: cannot find the directory of the launcher" >&2
    exit 1
fi
cd "$here" || {
    echo "install.sh: cannot enter the directory of the launcher" >&2
    exit 1
}
command -v cargo >/dev/null 2>&1 || {
    echo "install.sh: cannot find cargo, which builds and runs the installer" >&2
    exit 1
}
exec cargo run -q -p aealp-install -- "$@"
