. "$(cd "$(dirname "$0")" && pwd)/lib.sh" || exit 1
rm -rf ng; mkdir -p ng/__threads__/alpha; cd ng; cp ../a/__threads__/alpha/* __threads__/alpha/ 2>/dev/null
$U repair alpha 2>&1 | sed -e 's#/private[^ ]*/ng#.#g'| head -3; echo "repair nogit rc=${PIPESTATUS[0]}"
$U validate 2>&1 | sed -e 's#/private[^ ]*/ng#.#g'| head -3; echo "validate nogit rc=${PIPESTATUS[0]}"
# no __threads__ but git
rm -rf nt; mkdir nt; cd nt; git init -q -b main; echo r>r; git add .; git commit -qm i
$U repair alpha 2>&1 | head -3; echo "repair no-threads rc=${PIPESTATUS[0]}"
$U validate 2>&1 | head -3; echo "validate no-threads rc=${PIPESTATUS[0]}"
# configured pi branch different
mk pb; cd $A/pb; git branch -m trunk; git config umbod.pi.branch trunk; rm __threads__/alpha/INBOX.md
$U repair alpha --confirm 2>&1 | head -3; echo "rc=${PIPESTATUS[0]}"
