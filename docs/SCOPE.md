# Trashport — Scope (working title)

Draft 5, 2026-11-27. Section 13 lists what has been decided and what is still open. Everything else is a proposal until someone disagrees with it.

## 1. The game

You run a spaceport on a dusty backwater landing site. Ships land, and passengers, crews and cargo flow through your buildings. The tone is silly and light, like Two Point, but the problems are bigger than litter and vandalism: two species brawling in the customs queue, a refrigerated crate that grows legs and leaves, a giant amphibian asleep across Gate 3, and a raid on the lab you were not supposed to have.

Four pillars:

1. **Everything that arrives is a problem.** Two Point's engine is patients with funny illnesses. Ours is arrivals with funny problems. Every ship, passenger and crate can carry one.
2. **Mess is simulated, not decorative.** Grime, contamination and pests live on the tile grid and feed each other.
3. **Legit is safe, crooked is lucrative.** The same rooms and staff can run a pharmacy or a drug lab. The crooked version pays more and draws attention.
4. **Shared ground.** Multiplayer from the first build. Co-op players run one port. Competing players are neighbours on one landing site, and mess and trouble cross the fence.

## 2. Core loop

1. Accept **route contracts** from carriers. A route defines which ships arrive, how often, and who and what is on them.
2. Ships land. Passengers and cargo are **processed**: check-in, baggage, customs, security.
3. Passengers **dwell and spend**: food, shops, toilets, lounges.
4. They **depart**. On-time performance and passenger mood set your rating.
5. Rating and cash unlock better routes, or worse ones that pay more.

The route list is the difficulty dial. The sludge-hauler route pays double and leaves a slime trail through the concourse. The player chooses how much trouble to invite.

Player verbs: build, hire, set policy (prices, job priorities, who may enter which zone), and respond to incidents.

## 3. The shared simulation spine

The six systems requested are built from six shared primitives. This is the most important design choice in the document: it keeps six systems from becoming six separate codebases.

| Primitive | What it is | Used by |
|---|---|---|
| **Grid** | Square tiles, walls on tile edges, a `level` coordinate from day one | Everything |
| **Volume** | An enclosed region found by flood fill. Carries room type, owner, security zone and environment profile | Base design, security, contamination, future atmospheres |
| **Tile field** | One byte per tile per channel: grime, wear, four contamination channels | Grime, contamination, pests |
| **Agent** | Anything that walks: staff, patrons, visible pests. One set of needs, statuses and pathfinding | Staff, patrons, pests |
| **Job** | A unit of work posted by world state ("this tile is filthy") and claimed by staff by role, zone and priority | Staff, and every system that needs a response |
| **Good** | An item with tags: perishable, hazardous, live, contraband for faction X | Logistics, production, smuggling |

The mess systems form one loop:

- Foot traffic and ship exhaust create **grime**.
- Grime and uncollected trash feed **pests**.
- Pests damage stock and wiring and carry **contamination**.
- Contamination that is not cleaned leaves permanent stains, which is grime again, and corrodes structures, which is **wear**.

## 4. The six systems

Each system lists a first cut (enough to be fun) and what waits until later.

### 4.1 Base design

Recommended model: free-form walls and doors, with rooms designated afterwards, as in Prison Architect. Two Point's fixed room blueprints are simpler, but sealed volumes and security zones both need walls and doors to be real objects.

- The player draws foundations, walls and doors. The game detects enclosed volumes.
- **Walls sit on tile edges and straddle them.** A wall is centred on the grid line, with half its thickness in the tile on each side, so it belongs to neither room. Each edge is stored once in the grid. Corners and T-junctions get a joining post so the halves meet cleanly.
- The player assigns a room type to a volume. Each type has requirements (a Customs Hall needs a desk, a scanner and a queue marker). The room works when the requirements are met.
- **Zones** are painted on top: public, staff only, secure, quarantine. Doors enforce them.
- **Utilities** run on a separate layer under the floor: power, water, drains, ventilation. Ventilation matters later because it connects volumes.
- **Outdoors** is part of the base: landing pads, aprons, roads, fences. Dust comes in through open doors.
- Placement lays out a blueprint and costs money when ordered. Technicians build it, as Prison Architect's workers do: floors, walls and objects go up, and bulldozed things come down, as a technician gets to them. Building rules treat planned work as already built, so the player can lay out a whole building at once, and a blueprint can be called off for a full refund before it is built. Multiplayer has no pause, so hiring enough technicians is how a port builds faster.

**The site is chosen as a map type** when a game is created. The map type sets:

- The buildable area. The largest type is about eight times the area of a typical Two Point Campus map.
- The number of plots, and so the maximum number of competing players.
- The layout of the shared landing field and neutral ground.
- Later: terrain and climate, such as how much dust blows in.

Smaller map types exist for one or two players, so a solo game is not a small port lost in an eight-player site.

**Levels** are in from the start, with simple rules:

- An upper floor can only be built over a floor on the level below. No overhangs or open atria at first.
- Stairs and lifts are the only links between levels, for agents and for pathfinding.
- Volumes are detected per level.
- The view shows the selected level and everything below it. Levels above are hidden.

First cut: two or three levels, walls, doors, stairs, about ten room types, power and water, public and staff zones.
Later: lifts, basements, atria, ventilation, prefab modules, conveyors and baggage belts, blueprints that can be saved and shared.

### 4.2 Staff

| Role | Does |
|---|---|
| Janitor | Cleans grime, empties bins |
| Technician | Builds, repairs wear, fixes breakdowns, maintains utilities |
| Dock hand | Unloads ships, moves cargo and baggage |
| Clerk | Runs shops, food counters, check-in desks |
| Customs officer | Inspects passengers and cargo |
| Security | Patrols, breaks up fights, detains, guards |
| Medic | Treats sick and injured |
| Exterminator / Hazmat | Clears nests, cleans contamination |
| Chemist | Runs production (section 6) |

- Each staff member has skills that train up, two or three comic traits, needs (breaks, pay, morale) and a species.
- **Droids** are staff bought outright. No wages and no breaks, but they wear out, get grimy and need a technician.
- **Corruptibility** is a hidden stat. A corrupt customs officer waves your contraband through. A rival can also pay them.
- Work is assigned through the job board. The player sets priorities and zone assignments and does not order individuals around.

First cut: janitor, technician, dock hand, clerk. Skills, wages, break room.
Later: traits, training, droids, corruption, shifts, strikes.

### 4.3 Patrons

Patron kinds: departing passengers, arriving passengers, transit passengers on layover, ship crews, freight clients, tourists, VIPs, inspectors, and undesirables (smugglers, pickpockets, bounty hunters, fugitives, cultists).

A **species** is a data file that sets:

- Size, including how many tiles it occupies. The giant amphibian is a patron with a very large footprint.
- Needs and how fast they decay: hunger, thirst, toilet, rest, boredom, patience.
- Food preferences, with strong species biases and individual exceptions; actual dietary safety and facility compatibility are separate rules (section 4.3.1).
- Mess profile: what it leaves on the tiles it walks over.
- Temperament and which other species it fights with.
- Curiosity: how likely it is to do something fatal on its own, such as licking a spill, walking behind a running engine, or eating another species' food.
- Environment tolerance (section 10).

Each patron runs a simple plan: get processed, satisfy needs while waiting, reach the gate on time. Objects advertise which needs they satisfy, and patrons choose by distance and urgency.

First cut: three species, five needs, arrive–eat–toilet–depart.
Later: full processing chain, species conflicts, undesirables, VIP demands, groups and families.

### 4.3.1 Species and food cultures — first pass

Working world design, 2026-12-04. These names and preferences are proposals, not implemented simulation rules. The six existing patron models establish the initial roster. Keep their current internal ids so saves and model references remain stable; the names below are proposed display names. Body shape gives us a starting point for food texture and serving customs, not a compulsory personality, profession or diet.

| Working species name | Existing model / id | Silhouette and starting identity | Strong food biases | Usually less interested in |
|---|---|---|---|---|
| **Vellin** | `axolotl` | Pink, external gill fronds, delicate limbs. Descendants of shallow-water lagoon dwellers; food often arrives suspended in something clear and shimmering. | Cool, wet, translucent foods; delicate sweetness; small swimming morsels; soft gels. | Dry crumbs, heavy smoke, aggressively bitter crusts. |
| **Boggart** | `toad` | Broad green amphibian with a heavy belly and low stance. Reed-bed cooking favours rich sediment, soft prey and long fermentation. | Wriggling bites, earthy flavours, sour ferments, thick swamp broths. | Very sweet drinks and bland, sterile nutrient blocks. |
| **Korrun** | `bruiser` | Blue-grey, horned, huge shoulders and forearms. Dense upland tubers and mineral-rich foods inspired a cuisine of compression, cracking and slow heat. | Dense extruded meals, mineral crunch, toasted crusts, substantial portions. | Airy foams and tiny decorative servings. A love of delicate sweets is a useful individual exception. |
| **Pelagi** | `octopod` | Purple tentacles and a clear fluid helmet. Pelagic ancestry; a meal can be a little circulating ecosystem, sampled with several arms. | Saline broths, swimming food, slippery ribbons, gently electrically tingling gels. | Dry powders, sticky dough and food that sheds grit into the helmet. |
| **Serrik** | `lizard` | Tall green reptile, narrow muzzle, crest and long tail. Sun-warmed rock basins suggest hot surfaces, sharp aromatics and quick bites. | Hot food, brittle shells, sizzling oils, spicy or resinous flavours. | Cold bland gels and watery sweetness. |
| **Murrik** | `shaggy` | Small, densely furred, cream-coloured and nearly hidden behind its coat. Cool upland fungal forests suggest warm cultures, buried roots and fragrant food. | Warm fungal ferments, earthy sweetness, chewy strands, foods held together in a casing. | Thin brine and loose sticky syrup that gets into the fur. |

These are broad culinary traditions. A Vellin raised on a Korrun freighter might adore hot mineral biscuits. A Pelagi can order pizza with a hydration dip. Species do not determine occupation, intelligence or temperament. Each should have fancy restaurants, convenience food, regional disagreements and people who cannot cook.

The existing **scuttler** is a pest, not a seventh patron species. Give it opportunistic tastes for leaking nutrient paste, ferment cultures and escaped food. The giant amphibian in the concept art remains an unresolved visitor design; do not silently make it an oversized Boggart or invent a new ordinary patron model for it yet.

#### Food should look like it belongs somewhere else

A dish needs an appealing colour, texture or aroma as well as its joke. We want jade broth, iridescent skins, coppery crusts and warm violet steam. Not every meal is brown sludge with a suspicious name. Food can move because it is alive, because the bowl circulates it, or because the gel responds to heat; distinguish these in the description. Food organisms are ordinary nonsapient food species, never miniature patrons.

Draw from the breadth of science-fiction food: squeeze-tube space rations and meal pills; industrial vats and algae farms; shipboard recyclers and protein synthesizers; replicator convenience; bustling alien cantinas; aquatic habitats; generation-ship sourdough cultures; and luxurious meals made possible by unfamiliar physics. Use these as ingredients for original dishes. The port should contain both a battered ration dispenser and someone serving a cherished family recipe from a bucket.

| Dish / drink | What arrives and what it does | Strongest likely audience | Suggested service |
|---|---|---|---|
| **Ribbon Lunch** | A striped spiral of warm lentil-algae protein extrudes from a metal tube. Twist the collar for toasted mushroom, pepper or mineral-salt layers. The last squeeze makes a flower. | Korrun; Murrik for the mushroom version | Snack cabinet squeeze pouch; later a heated extruder |
| **Pocket Orchard** | A translucent tube of cool green gel. Squeezing it releases little fruit pearls which bloom into edible fronds on the tongue. | Vellin | Chilled snack cabinet |
| **Slurp Shoal** | Tiny silver noodle-eels circle through jade broth. Tap the bowl and they gather beneath the spoon. The aromatic broth is as prized as the shoal. | Pelagi, Vellin; Boggarts want the sour broth | Noodle counter; later an aerated serving bowl |
| **Grub Roll** | A warm split sponge-bun with a gently wriggling saffron grub and sharp reed pickle. A snug paper cuff keeps the filling from backing out. | Boggart, Serrik | Existing cabinet food, retaining `grub_roll` |
| **Void Noodles** | Violet ribbons wound into a cup. Add broth and the compressed coils unfold far beyond their apparent volume; toasted seeds give them a nutty finish. | Pelagi, Murrik | Existing cabinet food, retaining `void_noodles` |
| **Crater Chips** | Thin sheets of edible mineral-starch, blistered into tiny craters and dusted with smoked salts. They ring like crockery when poured out. | Korrun, Serrik | Existing cabinet food, retaining `crater_chips` |
| **Reactor Honeycomb** | Amber protein foam baked into a dense lattice, filled with hot savoury oil. Crack a cell and a little chimney of fragrant steam escapes. | Korrun, Serrik | Rock oven |
| **Singing Pickles** | Fermented reed pods in purple brine. Escaping gas whistles through the stems when the jar opens. Connoisseurs argue about the chord. | Boggart, Murrik | Chilled snack cabinet or diner side |
| **Motherpot** | Thick mushroom-and-root stew inoculated from a ship's ancestral starter. A pale edible skin slowly closes over each spoonful. Served with a pedigree on the lid. | Murrik, Boggart | Proposed identity for `mystery_stew` |
| **Sunspit Skewers** | Hollow seed shells filled with pepper resin and vat-grown protein. They pop in sequence on a hot stone, releasing citrus smoke. | Serrik, Korrun | Grill |
| **Static Custard** | Pale blue saline gel with tiny edible electrocyte beads. A spoonful gives a pleasant tongue tingle and makes nearby frills briefly stand up. | Pelagi; adventurous Vellin | Chilled dessert; intensity is a recipe option |
| **Cloud Dumplings** | Warm fungal parcels with an inflated starch membrane. They bob above the plate in its warm air plume until punctured with a fork. | Murrik, Vellin | Noodle counter / steamer |
| **Emergency Banquet No. 6** | A dull ration wafer expands in hot water into six colourful savoury lobes. Spacer comfort food; the sauce sachet remains impossible to open. | Korrun, Murrik; nostalgic travellers of any species | Cheap snack cabinet food |
| **Orbit Rings** | Crisp rings of buoyant pond tuber turn slowly on little rising bubbles of fragrant oil. The basket has a retaining mesh. | Serrik, Boggart | Existing deep-fryer meal, retaining `orbit_rings` |
| **Meteor Pizza** | A blistered mineral-flour base, fungal cheese and tiny savoury gel domes. The toppings burst in a succession of different flavours. | Korrun, Murrik; spicy variants for Serrik | Existing rock-oven meal, retaining `meteor_pizza` |
| **Sludge Fizz** | Moss-green fermented reed soda with a bright citrus head. The sediment climbs into the bubbles, then falls like rain. | Boggart, Murrik | Existing drink, retaining `sludge_fizz` |
| **Nebula Nectar** | An opalescent floral drink whose suspended fruit oils form slowly turning coloured clouds. Sweet, cool and faintly luminous. | Vellin | Existing drink, retaining `nebula_nectar` |
| **Brine Shake** | Chilled savoury kelp cream with buoyant green pearls. Roll the cup to mix the salinity layers; regulars order a particular tide. | Pelagi, Vellin | Existing drink, retaining `brine_shake` |

Other existing goods can stay on the menu while this develops. A recognisable burger or pie is useful beside a swimming bowl: the familiar form makes the unfamiliar filling readable. Regional recipes should share kitchens and ingredients where possible. A new cuisine should not require a whole new room.

#### Preferences are a pull, not a prohibition

Proposed implementation, to tune once it is playable:

- Give foods descriptive preference tags: `wet`, `dry`, `hot`, `cool`, `swimming`, `wriggling`, `extruded`, `crunchy`, `dense`, `chewy`, `fermented`, `fungal`, `mineral`, `saline`, `sweet`, `spicy`, `smoky`. These describe the served food; one dish can have several. Temperature here is a recipe tag, not a new thermal simulation.
- Give each species a small set of positive and negative weights for those tags. Start with +2 for a strong attraction and −1 for a mild aversion; unlisted tags are neutral. Cap the combined preference contribution so adding tags cannot make one dish universally unbeatable. A low score never makes edible food unavailable.
- On arrival, give each individual a stable favourite and aversion which can strengthen or reverse the species tendency. Keep them for that visit and through save/load. Do not reroll at every counter. Later, background and traits can explain them.
- Choose among reachable, stocked, affordable options using taste alongside travel distance, queue length, price, hunger and time before departure. Taste should matter at both venue selection and dish selection. Increasing urgency reduces its influence: a hungry Pelagi can buy a dry ration before boarding.
- Favourites improve meal satisfaction; an unfavoured meal still relieves hunger. No automatic illness or refusal for disliking a flavour. Actual toxins, allergens, atmosphere and incompatible feeding equipment need separate explicit rules if introduced later.
- Show the player a few readable preferences: “Usually likes: swimming food, brine. Personal favourite: Meteor Pizza.” A decision thought might be “Worth the queue for proper brine” or “Not my favourite. Still lunch.” Avoid presenting the species tendency as “only eats”.

The first balancing check is a mixed passenger arrival offered wet, dense and fermented foods at comparable prices and distances. Each should attract a different mix of patrons, with visible exceptions. A second check offers only a neutral affordable snack: everyone who can ordinarily eat it must still be able to buy it. A third makes the favourite expensive, sold out or too far away before departure: preferences must allow a practical fallback.

#### Port consequences and staging

Start with names, descriptions, food tags and purchase preferences using the existing cabinet and kitchen models. Tube extrusion, swimming-bowl animations, escaped ingredients and specialised appliances can follow; they are not prerequisites for the food-choice model.

Later, food service gives us specific management problems: a blocked extruder spits a rosette onto the ceiling; an aerator stops and a Slurp Shoal huddles sulkily at one side of the bowl; ferment jars whistle in the quiet lounge; escaping noodle-eels seek the nearest drain. Equipment failures create maintenance or cleaning work. Normal unfamiliar food is not automatically contamination.

Keep a few affordable crossover dishes on every early menu. More varied traffic makes a varied menu valuable, but the player should learn that by watching queues and reading preferences, not by discovering that an entire shipload is forbidden to eat anything.

### 4.4 Pests and infestations

| Type | Arrives by | Does | Countered by |
|---|---|---|---|
| Vermin | Breeding in grime and trash | Eats stock, chews cables, scares patrons | Cleaning, traps, exterminator |
| Hitchhikers | Cargo and luggage | Escapes, hides, multiplies | Cargo scanning, quarantine |
| Swarms | Open doors, vents | Spreads through ventilation | Sealing, filters |
| Growths | Spores on patrons | Spreads tile by tile like slow fire | Hazmat, burning it out |
| Parasites | Infected patrons | Rides patrons to their destination, which costs reputation | Medical screening |
| Megafauna | An incident (section 5) | Blocks a gate, eats a vending machine | Whatever the incident says |

Pests are simulated as **nest populations**, not as one entity per bug. A nest has a number that grows with nearby food and shrinks when treated. The visible critters are spawned from that number. This is cheap to simulate and cheap to send over the network.

First cut: one vermin type, nests, traps, janitors reduce food supply.
Later: the other types, predators you can buy that become their own problem.

### 4.5 Contamination

Four channels, each a tile field:

| Channel | Sources | Effect |
|---|---|---|
| **Bio** | Sick patrons, pests, spoiled cargo | Illness that spreads between agents |
| **Chem** | Freight spills, labs, leaking ships | Burns, corrosion, fire risk |
| **Rad** | Reactors, bad cargo | Slow harm, invisible without detectors, comic mutations |
| **Weird** | Anomalous cargo, experiments | The Rick and Morty channel: gravity flips, duplicated patrons, a tile where time runs slow |

- Contamination spreads three ways: diffusion within a volume, tracking on feet, and later through ventilation.
- Agents pick up statuses from it. Statuses change behaviour and can spread.
- **You only see what you can detect.** A contamination overlay shows only tiles covered by a sensor. Radiation without a detector is a mystery illness.
- Responses: hazmat cleaning, decontamination showers, quarantine by locking a zone's doors.

First cut: Bio and Chem, diffusion and tracking, hazmat job, quarantine zone.
Later: Rad, Weird, sensors as a gate on visibility, ventilation spread.

### 4.6 Grime and wear

Two separate fields, because two different staff fix them.

- **Grime** is dirt. Janitors remove it. It comes from foot traffic (multiplied by species mess profile), dust blown through doors, ship exhaust near pads, and spills. It lowers attractiveness, raises pest capacity, and at high levels causes slips.
- **Wear** is damage. Technicians repair it. It comes from use, corrosion and pests. It raises breakdown chance.
- Both have stages. Grime that is ignored long enough becomes **encrusted**, and ordinary cleaning no longer removes it. It needs a deep clean or a replacement.
- Rendering uses one shader that reads the tile field, so every surface gets dirtier without separate dirty versions of each model.

First cut: grime on floor tiles with three visible stages. Wear on objects only.
Later: grime on walls and objects, encrusting, weather, inspections that score cleanliness.

## 5. Incidents: the chaos engine

An **incident** is a data-defined event with a trigger, escalation stages, more than one way to resolve it, and consequences. A **director** chooses incidents against a threat budget that grows with port size, the routes accepted, and Heat (section 6).

Examples, including the three in the concept art:

- A refrigerated crate grows crab legs and leaves Freight Receiving. Catch it, or lose the cargo and gain a hitchhiker nest.
- A giant amphibian falls asleep across Gate 3. Flights must be reassigned. It can be lured with food, moved by six dock hands, or waited out.
- Two species with a grudge are placed in one queue. A brawl follows unless security separates them.
- A bounty hunter arrives for a passenger. Hand them over, protect them, or let them fight it out in the food court.
- A ship lands with a leaking hold and asks to stay.
- A surprise inspection, at the worst time.

Most incidents should be resolvable by systems the player already has. Special-case code is the exception.

### Saving and killing

Patrons and staff can die, in many ways, and many of them will try to without help. The game gives the player equal tools in both directions and does not say which is right.

- **Every hazard has a save path and a kill path.** A patron wandering toward the engine exhaust can be stopped by a railing, a warning sign or a dock hand. Or the railing can be left out.
- **Saving tools:** barriers, signs, medics, a medbay, decontamination, security set to restrain.
- **Killing tools:** security set to lethal force per zone, airlocks that open the wrong way, an incinerator with a generous intake, and plain neglect.
- **Death has consequences, not a verdict.** A body is a good tagged as a biohazard. It must be moved to a morgue or disposed of, or it becomes a Bio source. Witnesses lose mood. The carrier and the patron's faction lose standing with the port, and the Authority gains Heat, unless nobody saw.
- **Some deaths pay.** Bounties, troublemakers who would have cost more alive, and factions who wanted that passenger gone.

The result is a choice the player makes case by case. The fugitive in the food court can be protected, handed over, or lost in an unfortunate airlock incident, and each has a different price.

## 6. Economy: legit and otherwise

**Legit income:** landing fees, passenger spending, freight handling, concessions, carrier contracts.

**Production:** goods arrive as cargo, pass through machines in a lab or workshop, and leave as cargo. This is a small production chain, not a factory game. A chain is three or four steps.

**The legal line is a tag, not a separate system.** Every good is legal or contraband per faction. The same lab and the same chemist make licensed medicine or unlicensed party drugs. Substances are invented and comic, with effects on alien physiology, which keeps the tone light.

**Substances** are data files with two parts, an effect and an addiction strength.

- The **effect** is a status, using the same status system as contamination. Examples: the user sees everyone as clowns and reacts accordingly, or the user turns into goo for a while. Goo has a different footprint, leaves a trail (a grime source), and fits under doors (a security problem).
- **Addiction** adds a craving need to the patron. Addicted patrons come back to the port, which makes them repeat customers and a steady source of traffic and mess. Unmet cravings cause withdrawal behaviour, which is an incident source.
- Addiction can be strong. The consequences stay comic.
- Legal substances work the same way. The noodle bar's broth can be habit-forming too.
- In competitive play, addicts go to whoever sells. A rival can serve or poach the customer base another player created.

**Smuggling:** contraband passes through the port hidden in ordinary cargo. The player builds hidden storage, routes it around their own customs hall, and pays off staff.

**Heat** is a per-faction number measuring how much attention the player has drawn.

- It rises with illicit volume, spills, witnesses and tip-offs.
- It falls with time, bribes and clean inspections.
- High Heat brings inspections, then raids, then seizure.
- Rivals can raise a player's Heat by tipping off the authorities. This is the main lever in competitive play.

**Factions:** the Port Authority (regulator), carriers, a syndicate, and trade guilds. Standing with each opens and closes routes and contracts.

**Waste** is also a goods stream. Trash must go somewhere: compactor, incinerator, sold as scrap, or dumped illegally for Heat.

First cut: fees and spending only.
Later, in order: freight, production, contraband and Heat, factions.

## 7. Security and detention

The Prison Architect layer, sized to a port and not a prison.

- **Screening:** scanners and customs officers find contraband and undesirables. Throughput trades against thoroughness.
- **Zoning and doors:** access by zone, locked doors, keycards for staff.
- **Patrols and cameras:** coverage reduces theft and fights and reveals what happens in a zone.
- **The brig:** holding cells for detainees awaiting pickup by the authorities, who pay per detainee. Detainees have needs, hide contraband and try to escape.
- The player's own illicit operation must get past the player's own security, or the security must be bent to allow it.

This arrives late in the build order. It depends on patrons, goods and zones all working.

## 8. Multiplayer

Target: 1 to 8 players. Singleplayer is a multiplayer game with one player.

**Co-op.** One port. Any player can build anywhere. Permissions (who can spend, who can demolish) come later.

**Money in co-op is a setting** in the port's management screen, not a fixed rule:

- **Shared:** one wallet, everyone spends from it.
- **Separate:** each player has a wallet. Income is split by a rule the players choose, such as evenly or by who owns the room that earned it.

The players can change the setting at any time.

- Switching from shared to separate splits the wallet evenly.
- Switching from separate to shared merges the wallets.
- With separate wallets, a player can transfer money to another player by hand, to rebalance after a split or to fund a partner's build.

Separate wallets mean every room and object records who paid for it. That ownership record is needed for competitive play anyway.

**Competitive.** One landing site, one plot per player, shared landing field in the middle. Plots are separated by a strip of neutral ground, so no wall is shared between two owners.

- Ships and passengers choose a terminal by rating, fees and services.
- Common ground between plots is neutral. Pests, contamination, dust and brawls cross it.
- Competition runs through the normal systems, not through attack buttons: undercut fees, poach staff, tip off inspectors, accept the slime route and let it walk past the rival's food court.
- **Hidden information.** A player sees public areas of a rival's port, not what is behind staff doors. Smuggling only works as a mechanic if rivals cannot see it.

**Time.** No pause in multiplayer. Game speed is the lowest speed any player has requested. Singleplayer keeps pause.

**Joining.** A player can join a running game. The server sends a snapshot. The same snapshot format is the save file.

## 9. Technical approach

Versions checked against crates.io on 2026-11-26.

| Choice | Decision |
|---|---|
| Engine | Bevy 0.20.1 |
| Platforms | macOS first, then Windows |
| Window | Starts as a maximized window, not fullscreen or borderless |
| View | 3D with an orbit camera, as in the Two Point games. Perspective projection with a gentle (narrow) field of view. The camera circles a focus point on the floor of the selected level. Pan moves the focus, rotate orbits it, zoom changes distance. Walls near the camera are cut away |
| Networking | Server-authoritative, using `bevy_replicon` 0.45 with `bevy_replicon_renet` 0.21 as transport. Both support Bevy 0.20 |
| Content | Species, objects, rooms, goods and incidents are data files, hot-reloaded |
| UI | Bevy's built-in UI for the game, `bevy_egui` 0.43 for debug tools. Bevy's widget set should be evaluated in the first milestone before committing |

**Why server-authoritative and not lockstep.** Lockstep (every client runs the full simulation and only inputs are sent) is the classic choice for simulation games, and it is the wrong one here for three reasons:

1. It needs bit-identical floating point on Apple Silicon and x86 Windows, and a fixed system order in an engine that runs systems in parallel.
2. Every client holds the full game state, so hidden information cannot be enforced, and smuggling depends on it.
3. Joining a running game is hard.

With a server-authoritative model, clients send commands ("place wall here"), the server checks and applies them, and changed state is sent back. No client-side prediction is needed beyond showing a ghost of what the player is placing. `lightyear` 0.31 is the alternative if prediction or Steam transport is wanted sooner. It is a larger dependency than this game needs at the start.

**Code layout.** A Cargo workspace:

- `sim`: the whole simulation with no rendering. Runs headless.
- `protocol`: commands and replicated types shared by client and server.
- `client`: rendering, input, UI.
- `server`: a headless dedicated server binary.
- `game`: the shipped binary. Client plus an in-process server.

**Consequences of that layout:**

- Singleplayer runs the same code path as multiplayer, so multiplayer cannot quietly break.
- The simulation can be tested without a window: spawn 200 patrons and one toilet, run 1,000 ticks, check that a queue formed.
- A dedicated server costs nothing extra.

**Simulation rules that follow from networking:**

- Fixed tick, 10 per second to start. Faster game speeds run more ticks. Rendering interpolates between ticks.
- Tiles are not entities. The grid is chunked arrays of bytes. Changed chunks are sent as deltas at a low rate.
- Agents are entities. Position and current destination are replicated a few times a second and smoothed on the client.
- Pest populations and tile fields are sent coarsely. They only drive visuals on the client.
- The server filters what each client receives, which is how hidden information is enforced.

**Performance target:** 2,000 agents at 10 ticks per second on an M-series Mac, as a first target for the whole server. The second concept image shows about 1,300 in one port. Pathfinding is the main cost and will need shared flow fields for busy destinations, not a separate path search per agent. A headless stress test should exist from the second milestone.

**Eight players raises this.** Eight competing ports at the scale of the concept art is about 10,000 agents on one server, which is five times the first target. The agent budget is for the whole site, not per player. Each map type carries its own agent cap, set from the stress test, and traffic is scaled to fit under it. Network cost grows more slowly than agent count, because each client is only sent what it can see.

**The largest map type sets the storage design.** At eight times a Two Point Campus map, the grid must be stored in chunks, with only changed chunks sent to clients and only chunks near a client's view sent in detail. Pathfinding across a site that size needs two tiers: a coarse route between rooms and plots, then a fine route within one. Both are planned in from milestone 0, because adding them to a finished small-map design is a rewrite.

## 10. Later: internal environments

Different customers will need different interiors: ammonia atmosphere, low gravity, high pressure, cold. The design above already reserves the space for this:

- A **volume** carries an environment profile. The first version has one profile, Standard.
- A **species** carries a tolerance range. The first version has every species tolerate Standard.
- **Doors** become airlocks when the profiles on each side differ.
- **Ventilation** connects volumes.

One species' atmosphere is another's hazmat incident. An ammonia leak into the main concourse is a Chem contamination event using the system from 4.5. No new system is needed, only new data and the airlock rule.

Staff have species too, so an ammonia wing needs ammonia-breathing staff or suits.

## 11. Build order

Each milestone is playable and each runs in multiplayer.

| # | Milestone | Proves |
|---|---|---|
| 0 | **Skeleton.** Workspace, maximized window, orbit camera, grid, level switching. Two clients connect to one server and place walls and floors on two levels that both see | The networking model, code layout, and how camera and level controls feel |
| 1 | **First lunch rush.** One pad, one shuttle, passengers walk to a snack kiosk and a toilet, pay and leave. Hire a clerk. Stairs, so agents can reach an upper level | Agents, needs, pathfinding across levels, money. This is the third concept image |
| 2 | **Mess.** Grime, trash, janitors, technicians, one vermin type | Tile fields, jobs, the mess loop |
| 3 | **Freight and trouble.** Cargo handling, customs, the incident director, three incidents | Goods, incidents |
| 4 | **Neighbours.** Two plots on one site, shared traffic, hidden information | Competitive play |
| 5 | **Crooked.** Production chains, contraband, Heat, inspections and raids | The illicit economy |
| 6 | **Lockup.** Security zones, screening, the brig | The detention layer |
| 7 | **Atmospheres.** Environment profiles, airlocks, a second profile | Section 10 |

Competitive play is placed at 4, before the illicit economy, so that smuggling is designed against real rivals from the start.

## 12. Progression: gas station to spaceport

The game follows the Two Point pattern: research unlocks new things to install, and what is installed raises the port's profile, efficiency or capability. A new game starts as a one-pump gas station and ends as a full-service spaceport.

### Port class

The port has a class, like a Two Point hospital's stars. Each class has objectives to reach it and rewards for reaching it.

| Class | The port is | Reaching it opens |
|---|---|---|
| 1. Gas Station | A pad, a pump, a tank and a drinks fridge | The starting kit |
| 2. Truck Stop | Food, seating, staff, somewhere to sit out a refuel | Cleaning and maintenance, larger ships |
| 3. Waystation | Several pads, repairs, a proper shop | Freight, customs, the first incidents |
| 4. Regional Port | Passengers, gates, baggage, security | Scheduled routes, rivals take notice |
| 5. Full-Service Spaceport | Everything, including the things best not listed on the sign | Special atmospheres, the illicit economy at scale |

- **Objectives** are typed conditions read from data: ships served, reputation, pads, staff, cash earned, objects installed, research completed.
- **Rewards** are a cash grant, new research projects, and a traffic tier that decides which ship classes arrive and how often.
- The later classes line up with the build order in section 11: each milestone there fills in what a class promises.

### Reputation and appeal

- **Reputation** (0 to 100) is how well the port treats visitors. It moves slowly toward a target built from named terms: ships served against ships turned away, customer outcomes, cleanliness, broken equipment, visible pests. The player can see each term.
- **Appeal** is how many notice the port. Installed objects such as signs and lights add to it, with diminishing returns per kind.

### Research

- The player builds a research object, the Tinkering Bench, and sets a funding level. Funded benches produce research points. Researchers are room staff in the Tinker Shed, one per bench, and make the bench they work faster; a bench with nobody at it still works, slowly.
- Points go to one active project at a time, with a queue.
- Projects sit in three branches:
  - **Profile**: things that attract more and better ships.
  - **Efficiency**: things that make the port faster or cheaper to run.
  - **Capability**: things that let the port do something it could not.
- A project's effect is one of three kinds: it unlocks an object to build, it grants a modifier that another system applies (pump flow, shelf capacity, wholesale cost, staff speed, grime build-up, and so on), or it grants a named capability for a system to check.
- The tree is also the roadmap. Projects for systems that do not exist yet appear as "coming later" and cannot be researched.

### Rooms, bays and the promenade

The port grows by blocking out bays and furnishing them, as Two Point Museum does with its designated spaces. A row of bays along a concourse is a promenade.

- **A room is designated floor, not a walled box.** The player drags out an area, picks a type, and furnishes it. Bays are often open-fronted, so walls are the player's choice. Only some types, such as restrooms, must be enclosed with an entrance.
- **Room types are data**: shop, diner, snack bar, restroom, staff room, lounge, workshop. Each lists a minimum size, required objects by tag (a counter, a cooker, tables), optional objects that improve it, the customer needs it serves, and the staff it needs.
- **A diner can have a back kitchen.** A kitchen is a staff-only room that cooks for the diner it opens onto, through open floor or a doorway. The diner then needs no cooker of its own, only a counter and tables. Cooks work in the kitchen and come through to the counter when no clerk is on duty. The kitchen's cookers (grill, noodle counter, deep fryer, rock oven) set the menu. Its fridges, prep counters and dishwasher make it better, and a better kitchen cooks faster. Takings go to the diner's books; the kitchen's books carry its cooks' wages. The Waystation opens kitchens.
- **The game says what is missing.** Each room shows a checklist: too small, missing two tables, needs a wall on one side, no way in, no staff assigned. A room that meets its list is working.
- **Loose objects still work.** A drinks fridge standing alone on the apron sells drinks. Rooms are how the port scales up, not a requirement.
- **Rooms earn as units.** A working diner has a counter where customers order, a cook, tables where they sit, and its own income and running costs. The player compares bays, not individual fridges.
- **Rooms are what classes and research unlock.** A Truck Stop can open a diner; a Waystation a proper shop. This replaces unlocking loose objects one at a time for most of the tree.
- **Foot traffic comes from passengers.** Crew on a refuelling stop are a trickle. A promenade needs passengers on layover, who arrive with time to kill and money to spend. They are the first patron kind after crew.

This refines the base design in section 4.1: free-form walls stay, but a room's identity comes from its designation. Sealed volumes found by flood fill are still needed later for atmospheres and are a separate layer.

### Rules that follow

- An object with no unlock rule is always buildable, so adding content never makes something unbuildable by accident.
- Unlocks are enforced on the server. The client only displays them.
- Every tuning number a project changes goes through one published table of modifiers, not through special cases in each system.

## 13. Decisions

### Decided

1. **3D with an orbit camera**, in the style of the Two Point games.
2. **Levels are in from the first milestone**, to get the controls right early. If they prove costly, the fallback is to keep the `level` coordinate and ship one level.
3. **Patrons and staff can die in many ways.** The player gets equal tools to save and to kill, and the game leaves the choice to them (section 5).
4. **The illicit side stays light-hearted.** Substances can be strongly addictive. Effects are comic: seeing clowns, turning into goo (section 6).
5. **Sandbox first.** Campaign sites wait, since they need careful tuning.
6. **Walls sit on tile edges and straddle them**, half in each neighbouring tile (section 4.1).
7. **Co-op money is a player setting**, shared or separate, in the management screen. Players can change it at any time. A switch to separate splits the wallet evenly, and players can transfer money by hand afterwards (section 8).
8. **1 to 8 players.**
9. **Perspective camera with a gentle field of view**, as in the Two Point games.
10. **Site size comes from a map type** chosen at game creation. The largest is about eight times a typical Two Point Campus map (section 4.1).
11. **Progression follows the Two Point pattern.** Research unlocks things to install, which raise profile, efficiency or capability. The port starts as a gas station and ends as a full-service spaceport (section 12).
12. **One crate per major functional area** (see CLAUDE.md for the list).
13. **Rooms are designated bays**, furnished to a checklist, in the manner of Two Point Museum. The target is a promenade of shops, food and restrooms along a concourse (section 12).

### Open

1. **Agent cap per map type.** This is a measurement, not a preference. The stress test in milestone 2 sets it (section 9).
