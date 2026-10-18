. "$(cd "$(dirname "$0")" && pwd)/lib.sh" || exit 1
mk p; cd $A/p; rm __threads__/alpha/INTENT.md __threads__/alpha/INBOX.md; ln -s /nonexistent/dir/x __threads__/alpha/INBOX.md
$U repair alpha --confirm 2>&1 | sed -e 's#/private[^ ]*/p/#./#g' | head -5; echo "rc=${PIPESTATUS[0]}"
ls -la __threads__/alpha | sed -e 's#^#  #'
$U --json repair alpha --confirm 2>&1 | sed -e 's#/private[^ ]*/p/#./#g' | head -3
$U validate --fix --confirm 2>&1 | sed -e 's#/private[^ ]*/p/#./#g' | head -5; echo "validate --fix rc=${PIPESTATUS[0]}"
