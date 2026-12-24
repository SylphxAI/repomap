# Structured prediction on development slates

[51558301810](https://github.com/SylphxAI/repomap/actions/runs/51558301810) at `bfea537`, manual dispatch of bench.yml. [Protocol](../../COHESION.md). Counts on the same captured production slates as the [previous estimator](../51553380347) by design (fresh captures). First block includes tests in lookup; second excludes engine-identified test paths from lookup and gold and omits empty gold. OOF holds out each project. No case outputs, sealed inputs, or production timings.

View | Top-one | All@10 | Multi@10 | All wins/losses
---|---:|---:|---:|---:
History OOF |641→652|646→664/1441|229→232/851|26/8
Report OOF |223→224|330→334/472|65→65/151|11/7
Report DEV |41→42|61→59/82|25→22/43|2/4
Subjects diagnostic |43→42|58→58/82|22→23/43|4/4
Subjects DEV |225→235|222→226/514|66→64/292|8/4
Python DEV |86→91|141→142/182|20→21/40|2/1
History OOF filtered |642→644|818→850/1258|193→209/483|46/14
Report OOF filtered |223→224|330→334/472|65→65/151|11/7
Report DEV filtered |42→43|60→59/82|24→22/43|3/4
Subjects diagnostic filtered |41→42|58→60/82|22→24/43|4/2
Subjects DEV filtered |222→227|281→283/444|53→51/168|12/10
Python DEV filtered |83→96|143→144/182|22→22/40|2/1

Multi-file recall on complete sets did **not** transfer to either held-out subject DEV or report DEV panels, despite improvements on filtered training projects and in Python top-one. Do not port this approximation.
