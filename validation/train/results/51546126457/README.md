# Frozen open Python transfer

[51546126457](https://github.com/SylphxAI/repomap/actions/runs/51546126457) at `bc6f723` using the [frozen model](../51542324247) without the encoder. See [eligibility and limits](../../python_dev/README.md), `refs.log` for the digests and `summary.json` for all project groups. This is development data, not a blind test.

* File order: All@10 134→138/182 (8 wins, 4 losses, ceiling 169), multi 19→19/40, top-one 84→89, MRR .572→.608. No evidence of multi-file gain.
* Separately, original file order: any exact range 5→6, multi 1→2, all old ranges 3→3. Any overlap 88→83, multi 28→27, all old ranges 52→47. Same ten raw slots; 181,163→174,733 lines counting repeated lines. One more exact hit does not justify five lost overlaps.

These arms do not estimate the effect of combining the two policies or deploying either.
