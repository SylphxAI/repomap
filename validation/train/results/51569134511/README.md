# Independent candidate streams: no replicated improvement

[51569134511](https://github.com/SylphxAI/repomap/actions/runs/51569134511), manual bench.yml at `e109bb2`. [Protocol](../../FUSION.md); refs.log for hashes. Counts in order **native / heading / ballot / both**. All@10 and multi require the entire target set in the first ten unique paths. Core excludes tests, including targets; diagnostic reuses the reports' tasks.

View | n (multi) | All@10 | Multi | Top-one | All in 100 raw
---|---:|---:|---:|---:|---:
Reports DEV |82 (43)|61/61/58/59|25/25/24/24|41/41/34/36|77/78/78/79
Reports DEV core |82 (43)|60/61/57/57|24/25/23/23|42/41/38/36|78/79/79/80
Subject diagnostic |82 (43)|58/58/59/59|22/22/23/23|43/43/40/40|79/79/79/79
Subject diagnostic core |82 (43)|58/58/59/59|22/22/23/23|41/41/39/39|79/79/79/79
Subjects DEV |514 (292)|222/222/216/216|66/66/60/60|225/225/225/225|391/391/393/393
Subjects DEV core |444 (168)|281/281/283/283|53/53/54/54|222/222/221/221|374/374/373/373
Python DEV |182 (40)|141/141/142/142|20/20/21/20|86/87/87/91|170/175/171/174
Python DEV core |182 (40)|143/143/144/141|22/21/21/21|83/86/87/90|178/179/178/178

Heading increases the Python ceiling, but not one newly available complete set became a top-ten win. Ballot loses six multi hits on inclusive subject DEV. Reject. No blind evaluation or runtime claim.
