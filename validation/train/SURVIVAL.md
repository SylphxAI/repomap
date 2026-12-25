# Optimize the probability of a successful decision

[Sets](SETS.md) outputs a distribution on patches. We can instead directly train a distribution on **actions**. Not the report's correct answer or cardinality, but which ten paths to spend a fixed context budget on. Given a fixed query and evidence, an action A costs one if even one edited path is missing. It needn't order the selected paths. Every admissible action includes the first two native paths, and chooses B=8 from C, the remaining candidates in the native slate. Short slates are copied, with no possible choice. Log propensity of an action is the sum of its selected logits minus the log normalizer. Maximum propensity inference is just top-k.

For feasible slates and G the still required paths, minimize the negative log probability of *any successful action*:

```
log e_B(w(C)) - sum(log w(G)) - log e_{B-|G|}(w(C minus G))
```

Here log w is the logit clamped to ±25, and e is an elementary symmetric polynomial. Use Sets' exact sum of products recurrence, including e_0 = 1. This is not maximizing expected hits or a relaxation of sorted ranks. The logit gradient (inside clamp) is the action inclusion probability minus inclusion probability conditioned on success. A leading path can no longer consume gradient just because it's second rather than first. No interference from distracting partial labels. Tradeoff: little supervision for the very top and from hopeless slates. Omit reports with no possible decision, or no possibility of success or failure, **only in fitting**. Preserve same batch order with zero loss on such rows, normalize over informative rows. No weight update on an empty batch.

Training only, one fixed intervention: replace loss on [Perturb](PERTURB.md) captures; identical model, training seed, 10 epochs, batch size, optimizer, native candidate pool, decision rule and 17/6 project split. No Union data. Require faithful replay of Perturb 1208 complete and 230 multi as control. Report paired complete counts, number of projects better vs worse and changes in multi. Require ≥6pp gain in complete vs native, ≥1pp gain vs Perturb, strictly more multi complete than both, and more projects better than worse vs Perturb. Only on pass freeze single all-training fit, compare to native and Perturb on both open report panels in CI (≥5pp vs native and strictly better than both methods in complete and multi on both). No follow-ups to failures or tuning. Passing a repeatedly used training screen isn't evidence of generalization or compliance with any product budget. No sealed or SWE inputs.

Reproduce as for Perturb through capture. Then `python -B -m unittest test_survival; mkdir survival; OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 python -B survival_fit.py LAT DATA survival/screen.json`.

[Screen](survival/screen.json): reject. 1190/1922 vs 1108 native and 1208 control; 223 multi vs 191 and 230. Only one project better than control, four worse (43 wins, 61 losses). No advancement, no further attempts at action losses. Related negative result: [Lottery](LOTTERY.md) previously tried the same action distribution with an additive **non-log** objective on Lattice, rather than a standalone log loss with partial views; don't interpret these as independent findings.
