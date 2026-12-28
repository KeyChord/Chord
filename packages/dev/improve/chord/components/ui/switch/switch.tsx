import { Label } from "@chord/dev.improve.chord.components.ui.label";
import { Switch as HeroSwitch } from "@heroui/react/switch";
import type { ComponentProps, ReactNode } from "react";

type SwitchProps = Omit<
  ComponentProps<typeof HeroSwitch>,
  "size" | "className" | "children" | "isSelected" | "defaultSelected" | "isDisabled" | "onChange"
> & {
  checked?: boolean;
  disabled?: boolean;
  onCheckedChange?: (checked: boolean) => void;
};
function Switch({ checked, disabled, onCheckedChange, ...props }: SwitchProps) {
  return (
    <HeroSwitch
      {...props}
      isSelected={checked}
      isDisabled={disabled}
      onChange={onCheckedChange}
      size="md"
      className="shrink-0"
    >
      <HeroSwitch.Content>
        <HeroSwitch.Control>
          <HeroSwitch.Thumb />
        </HeroSwitch.Control>
      </HeroSwitch.Content>
    </HeroSwitch>
  );
}
/** A Settings row: the label and what it does on the left, its switch on the right. */
function SettingSwitchRow({
  id,
  label,
  description,
  checked,
  disabled,
  onCheckedChange,
  children,
}: {
  id: string;
  label: string;
  description: string;
  checked: boolean;
  disabled?: boolean;
  onCheckedChange: (checked: boolean) => void;
  children?: ReactNode;
}) {
  return (
    <div className="preference-row">
      {/* Like System Settings, the explanation sits under the label instead of behind a button. */}
      <div className="min-w-0 flex-1">
        <Label htmlFor={id} className="preference-label">
          {label}
        </Label>
        <p id={`${id}-description`} className="preference-description">
          {description}
        </p>
        {children}
      </div>
      <Switch
        id={id}
        aria-label={label}
        aria-describedby={`${id}-description`}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onCheckedChange}
      />
    </div>
  );
}
export { SettingSwitchRow, Switch };
