# shellcheck shell=bash
# Sourced, not run, by install.sh and rollback.sh: how they tell whether a
# runner folder holds a registration.
#
# config.sh writes the registration to .runner, and newer runners (2.33x)
# also to .runner_migrated, with the credentials beside them. config.sh
# counts a folder as configured if either file is there, so both must be
# read, and both cleared, or a folder copied or left behind still looks
# registered.
RUNNER_CONFIG_FILES=(.runner .runner_migrated .credentials .credentials_migrated .credentials_rsaparams)

# runner_config DIR: prints the registration file in DIR; fails if none.
runner_config() {
    local f
    for f in .runner .runner_migrated; do
        if [ -f "$1/$f" ]; then printf '%s\n' "$1/$f"; return 0; fi
    done
    return 1
}

# runner_forget DIR: deletes DIR's registration and credentials (locally
# only; GitHub must already have dropped it).
runner_forget() {
    local f
    for f in "${RUNNER_CONFIG_FILES[@]}"; do rm -f -- "${1:?}/$f" || return 1; done
}
