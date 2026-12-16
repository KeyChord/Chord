import { toast, Toaster } from "@chord/dev.improve.chord.components.ui.toast";
import { QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import { Outlet } from "@chord/com.npmjs.tanstack__react-router";
import {
  createQueryClient,
  errorMessage,
  refetchOnFocus,
} from "@chord/dev.improve.chord.lib.state/query-client";

refetchOnFocus();
/** Shared by every page. Exported so Storybook can clear it between stories. */
export const queryClient = createQueryClient({
  onMutationError: (error) => toast.danger(errorMessage(error, "Something went wrong.")),
});

export function RootLayout() {
  return (
    <QueryClientProvider client={queryClient}>
      <Outlet />
      <Toaster />
    </QueryClientProvider>
  );
}
