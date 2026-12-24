# Passage walks in production slates

[51565967676](https://github.com/SylphxAI/repomap/actions/runs/51565967676) manual `bench.yml` at `aa88289`. See [DIFFUSION](../../DIFFUSION.md) for frozen development protocol, refs.log for hashes. Counts: production → native linear control → same with passage walks. Wins/losses compare walk to production on All@10. Filtered (_core) drops test targets and empty queries; diagnostic and report DEV share fixes. OOF is grouped cross-validation, not fresh test.

View | n (multi) | All@10 | Multi | Top-one | W/L
---|---:|---:|---:|---:|---:
History OOF |1441 (851)|646→666→674|229→233→234|641→655→669|37/9
History OOF core |1258 (483)|818→853→862|193→207→211|642→655→671|60/16
Reports OOF either |472 (151)|330→334→343|65→64→65|223→223→227|22/9
Reports DEV |82 (43)|61→58→59|25→21→23|41→42→44|4/6
Reports DEV core |82 (43)|60→58→58|24→21→23|42→44→44|5/7
Subject diagnostic |82 (43)|58→58→59|22→22→24|43→42→40|5/4
Subject diagnostic core |82 (43)|58→59→60|22→22→24|41→42→39|6/4
Subjects DEV |514 (292)|222→225→229|66→64→64|225→234→240|10/3
Subjects DEV core |444 (168)|281→278→289|53→47→52|222→226→237|17/9
Python DEV |182 (40)|141→141→143|20→21→22|86→93→93|4/2
Python DEV core |182 (40)|143→143→146|22→22→24|83→98→95|4/1

Walk beats the linear control or ties it on every All@10 but doesn't clear the production bar. Fewer complete report DEV hits, fewer multi hits on both subject DEV views and fewer correct first hits on the subject diagnostic than production. Do not promote or infer blind/Verified results. No runtime or span claims.
