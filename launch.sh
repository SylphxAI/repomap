set -e
[ ! -e hold/raw ]
[ -e candidate ]
[ "$(git -C ship rev-parse HEAD)" = 'e4b28697caf389c70062c60e466fd3fb3305ad6b' ]
[ "$(git -C base rev-parse HEAD)" = 'bf30095195bae336dd903906f4d25e7a92a44010' ]
(cd hold; echo 'cc777bff8ac4355b3afb7d381d8f81685bf6403d88d90bfc7e3d5e9f7eba41b4  LOCK' | sha256sum -c; sha256sum -c LOCK DRAFT)
python3 hold/prepare.py
wc -c hold/{inputs,labels,origins}
python3 hold/validate.py >hold/verified
(cd hold; sha256sum -c SEAL)
python3 hold/reconstruct.py
date -u
python3 -u hold/run.py contest
date -u
(cd hold; LC_ALL=C sha256sum raw/* >RAW; wc -l RAW; sha256sum RAW)
echo success
