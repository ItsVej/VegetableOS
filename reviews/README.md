# Review records

Each PR gets one file at `reviews/p<n>/<task-id>.md`, for example `reviews/p1/VOBP1T3.md`. Each phase gate
gets `reviews/p<n>/gate.md`.

Every record contains:

- the PR number, branch and reviewed commit SHA;
- the exact Opus command (`claude -p "..." --model opus`) and the review skills it loaded;
- the Opus output, or a faithful summary with the verdict line quoted;
- each finding, how it was resolved, and the checks rerun (commands and results);
- the final verdict, which must be `CLEAN REVIEW` before merge.

Gate records add the independent reviewers, every PR and SHA in the stack, and the phase verdict.
