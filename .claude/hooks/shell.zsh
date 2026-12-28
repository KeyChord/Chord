# Read before each command of Claude Code's Bash tool, by the SessionStart hook in ../settings.json. Agents write Bash, and this Mac's shell is zsh.
# Tested by packages/dev/improve/chord/configs/agent-evals in the Chord repository, which has the same file.
if [ -n "${ZSH_VERSION:-}" ]; then
  # A pattern that matches nothing is passed on, as in Bash, instead of stopping the line: `grep --include=*.md`, `ls *.x`.
  setopt no_nomatch
fi

# The folder stays the same from one command to the next, also when several are sent at once, so a path often starts where an
# earlier one did. A folder that isn't there is looked for in each folder above, up to the repository's root. The folder around
# the root counts too if it is a repository itself, as KeyChord is. A worktree's isn't, so this never leads to the main checkout.
cd() {
  if [ $# -eq 1 ] && [ -n "$1" ] && [ ! -d "$1" ]; then
    case "$1" in
    /* | -* | +* | '~'*) ;;
    *)
      _up="$PWD" _to="$1" _last=0
      while [ "${_to#../}" != "$_to" ]; do _to="${_to#../}"; done
      while [ -n "$_up" ]; do
        if [ -d "$_up/$_to" ]; then
          echo "cd: there is no $1 in $PWD, so this went to $_up/$_to" >&2
          builtin cd "$_up/$_to"
          return
        fi
        [ $_last = 1 ] && break
        if [ -e "$_up/.git" ]; then
          [ -e "${_up%/*}/.git" ] || break
          _last=1
        fi
        _up="${_up%/*}"
      done
      ;;
    esac
  fi
  builtin cd "$@"
}

# With -E, Apple's git finds nothing for \b, \w, \d and \s, and says no error. Perl's patterns, -P, have them.
git() {
  case " $* " in
  *" grep "*'\'[bwds]*) ;;
  *)
    command git "$@"
    return
    ;;
  esac
  _seen=0 _count=$#
  while [ $_count -gt 0 ]; do
    _word="$1"
    shift
    if [ $_seen = 1 ]; then
      case "$_word" in
      --) _seen=2 ;;
      --extended-regexp) _word=--perl-regexp ;;
      # Letters only, and none before the E that takes a value, such as -e.
      -*[!a-zA-Z]* | -*[efmABCO]*E*) ;;
      -E* | -[a-zA-Z]*E*) _word="${_word%%E*}P${_word#*E}" ;;
      esac
    elif [ "$_word" = grep ]; then
      _seen=1
    fi
    set -- "$@" "$_word"
    _count=$((_count - 1))
  done
  unset _seen _count _word
  command git "$@"
}
