- **Release runs wait out a runner shortage.** A script reruns a release's
  jobs that GitHub gave no runner, up to 16 times, and stops at a job that
  ran and failed (fixes #1494).
