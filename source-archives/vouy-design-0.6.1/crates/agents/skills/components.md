Components

1. Something that appears twice is a component. Make it before the second copy with a component tag or design_component.
2. Name components by what they are ("Button", "List row"), and properties by what they change ("Size", "State", "Icon").
3. Use variants for looks that exclude each other (primary, secondary), a yes/no property for parts that can be missing, and a text property for words.
4. Build with auto layout, so that an instance grows with its words.
5. States of a control: default, hover, pressed, focus, disabled, and loading or error where they occur.
6. Change instances only through their properties. If you detach one, the component lacks a property.
7. Keep main components on their own page, named "Components", in rows with a label.
Check with design_component list that the design has no copies that should be instances.
