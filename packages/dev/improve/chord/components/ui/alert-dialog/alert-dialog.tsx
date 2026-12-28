import { AlertDialog as HeroAlertDialog } from "@heroui/react/alert-dialog";
import { Description } from "@heroui/react/description";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import type { ComponentProps, ReactNode } from "react";

function AlertDialog({
  open,
  ...props
}: Omit<ComponentProps<typeof HeroAlertDialog>, "isOpen"> & { open?: boolean }) {
  return <HeroAlertDialog {...props} isOpen={open} />;
}
/** Pass `isOpen` and `onOpenChange` to open it without a trigger, such as from a menu item. */
function AlertDialogContent({
  children,
  size = "default",
  isOpen,
  onOpenChange,
  ...props
}: ComponentProps<typeof HeroAlertDialog.Dialog> &
  Pick<ComponentProps<typeof HeroAlertDialog.Backdrop>, "isOpen" | "onOpenChange"> & {
    size?: "default" | "sm";
  }) {
  return (
    <HeroAlertDialog.Backdrop isOpen={isOpen} onOpenChange={onOpenChange}>
      <HeroAlertDialog.Container size={size === "sm" ? "sm" : "md"}>
        <HeroAlertDialog.Dialog {...props}>{children}</HeroAlertDialog.Dialog>
      </HeroAlertDialog.Container>
    </HeroAlertDialog.Backdrop>
  );
}
const AlertDialogHeader = HeroAlertDialog.Header;
const AlertDialogTitle = HeroAlertDialog.Heading;
const AlertDialogFooter = HeroAlertDialog.Footer;
function AlertDialogDescription(props: ComponentProps<typeof Description>) {
  return <Description {...props} slot="description" />;
}
function AlertDialogCancel(props: ComponentProps<typeof Button>) {
  return <Button variant="outline" {...props} slot="close" autoFocus />;
}
function AlertDialogAction(props: ComponentProps<typeof Button>) {
  return <Button {...props} slot="close" />;
}
/** Asks before one destructive action; `action` names its button. */
function ConfirmDialog({
  title,
  description,
  action,
  onConfirm,
  ...props
}: Pick<ComponentProps<typeof AlertDialogContent>, "isOpen" | "onOpenChange"> & {
  title: ReactNode;
  description: ReactNode;
  action: string;
  onConfirm: () => void;
}) {
  return (
    <AlertDialogContent size="sm" {...props}>
      <AlertDialogHeader>
        <AlertDialogTitle>{title}</AlertDialogTitle>
        <AlertDialogDescription>{description}</AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction variant="destructive" onClick={onConfirm}>
          {action}
        </AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  );
}
export {
  AlertDialog,
  AlertDialogContent,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogCancel,
  AlertDialogAction,
  ConfirmDialog,
};
