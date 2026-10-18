. "$(cd "$(dirname "$0")" && pwd)/lib.sh" || exit 1
mk q; cd $A/q; printf '# Questions\n\n## Q-001 what?\n' > __threads__/alpha/QUESTIONS.md; git commit -qam q
$U answer -t alpha -i Q-001 "x" 2>&1 | head -3; echo "answer rc=${PIPESTATUS[0]}"
$U validate alpha 2>&1 | head -3; echo "validate alpha rc=${PIPESTATUS[0]}"
$U repair alpha 2>&1 | head -12; echo "repair rc=${PIPESTATUS[0]}"
$U repair alpha --confirm 2>&1 | head -12; echo "repair confirm rc=${PIPESTATUS[0]}"
$U validate --fix --confirm 2>&1 | sed -e 's#/private[^ ]*/q/#./#g' | head -12; echo "validate --fix --confirm rc=${PIPESTATUS[0]}"
$U validate >/dev/null; echo "validate rc=$?"
