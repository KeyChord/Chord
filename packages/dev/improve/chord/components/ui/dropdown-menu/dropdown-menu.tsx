import { Dropdown } from "@heroui/react/dropdown";
import type { ComponentProps } from "react";

const DropdownMenu = Dropdown;
function DropdownMenuContent({ children, ...props }: ComponentProps<typeof Dropdown.Popover>) {
  return (
    <Dropdown.Popover {...props} placement="bottom end">
      <Dropdown.Menu aria-label="Repository actions">{children}</Dropdown.Menu>
    </Dropdown.Popover>
  );
}
function DropdownMenuItem({
  variant,
  onSelect,
  ...props
}: Omit<ComponentProps<typeof Dropdown.Item>, "variant" | "onSelect"> & {
  variant?: "destructive";
  onSelect?: () => void;
}) {
  return (
    <Dropdown.Item
      {...props}
      variant={variant === "destructive" ? "danger" : undefined}
      onAction={onSelect}
    />
  );
}
export { DropdownMenu, DropdownMenuContent, DropdownMenuItem };
