"""Independent OCCT check of the involute gear profile.

This script does not read the kernel's STEP file. It rebuilds the same
mathematical profile from the standard full-depth involute formulas, makes
exact circular tip and root arcs with OCCT's `Part.ArcOfCircle`, uses 200
straight chords per flank, extrudes the face and cuts a cylindrical bore. Run
it with FreeCAD 1.1's `freecadcmd.exe`.

The kernel's built outline uses the same formula but chooses its chords so the
midpoint of every chord stays within 0.0015 mm of the involute. The built
volume is therefore a few parts in 10^5 larger than this check's, which uses
more chords.

Result on 2026-12-18, module 2, 8 teeth, thickness 10, bore diameter 6:
    FreeCAD volume 1919.8353126339218, area 2085.664032665013
    Kernel volume  1919.9593991850088, area 2085.674744060851
    Exact involute area * thickness - bore volume: 1919.8320511638266
"""

import math

import FreeCAD as App
import Part

MODULE = 2.0
TEETH = 8
PRESSURE_ANGLE_DEG = 20.0
THICKNESS = 10.0
BORE_RADIUS = 3.0
CHORDS_PER_FLANK = 200


def polar(radius, angle):
    return App.Vector(radius * math.cos(angle), radius * math.sin(angle), 0.0)


def involute(t):
    return t - math.atan(t)


def build_profile():
    alpha = math.radians(PRESSURE_ANGLE_DEG)
    pitch = MODULE * TEETH / 2.0
    base = pitch * math.cos(alpha)
    tip = pitch + MODULE
    root = pitch - 1.25 * MODULE
    step = 2.0 * math.pi / TEETH
    theta0 = math.pi / (2.0 * TEETH) - (math.tan(alpha) - alpha)

    t_start = 0.0 if root <= base else math.sqrt((root / base) ** 2 - 1.0)
    theta_start = theta0 + involute(t_start)
    t_tip = math.sqrt((tip / base) ** 2 - 1.0)
    theta_tip = theta0 + involute(t_tip)

    samples = [
        t_start + (t_tip - t_start) * index / CHORDS_PER_FLANK
        for index in range(CHORDS_PER_FLANK + 1)
    ]

    def flank(centre, t, right):
        radius = base * math.sqrt(1.0 + t * t)
        angle = theta0 + involute(t)
        return polar(radius, centre + (angle if right else -angle))

    edges = []
    for index in range(TEETH):
        centre = index * step
        if root <= base:
            edges.append(
                Part.LineSegment(
                    polar(root, centre - theta_start),
                    polar(base, centre - theta0),
                ).toShape()
            )
        previous = flank(centre, t_start, False)
        for t in samples[1:]:
            point = flank(centre, t, False)
            edges.append(Part.LineSegment(previous, point).toShape())
            previous = point
        tip_circle = Part.Circle(App.Vector(0, 0, 0), App.Vector(0, 0, 1), tip)
        edges.append(
            Part.ArcOfCircle(tip_circle, centre - theta_tip, centre + theta_tip).toShape()
        )
        previous = flank(centre, t_tip, True)
        for t in reversed(samples[:-1]):
            point = flank(centre, t, True)
            edges.append(Part.LineSegment(previous, point).toShape())
            previous = point
        if root <= base:
            edges.append(
                Part.LineSegment(
                    polar(base, centre + theta0),
                    polar(root, centre + theta_start),
                ).toShape()
            )
        root_circle = Part.Circle(App.Vector(0, 0, 0), App.Vector(0, 0, 1), root)
        edges.append(
            Part.ArcOfCircle(
                root_circle, centre + theta_start, centre + step - theta_start
            ).toShape()
        )
    return Part.Face(Part.Wire(edges))


def main():
    solid = build_profile().extrude(App.Vector(0, 0, THICKNESS))
    bore = Part.makeCylinder(
        BORE_RADIUS, THICKNESS, App.Vector(0, 0, 0), App.Vector(0, 0, 1)
    )
    solid = solid.cut(bore)
    print("VOLUME", solid.Volume)
    print("AREA", solid.Area)
    print("SOLIDS", len(solid.Solids), "VALID", solid.isValid())


if __name__ == "__main__":
    main()
