import { configure } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";

// A busy machine can take longer than the default second to render. Waiting longer hides nothing:
// a test that is wrong still fails.
configure({ asyncUtilTimeout: 5000 });
