import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_map/flutter_map.dart';
import 'package:latlong2/latlong.dart';

class BusMarkerPosition {
  final String id;
  final LatLng point;
  final double? bearing;
  final String tooltip;
  final Color color;
  final VoidCallback? onTap;

  const BusMarkerPosition({
    required this.id,
    required this.point,
    required this.tooltip,
    this.bearing,
    this.color = Colors.blue,
    this.onTap,
  });
}

class AnimatedBusMarkerLayer extends StatefulWidget {
  final List<BusMarkerPosition> positions;
  final Duration duration;

  const AnimatedBusMarkerLayer({
    super.key = const ValueKey<String>('animated-bus-marker-layer'),
    required this.positions,
    this.duration = const Duration(milliseconds: 1200),
  });

  @override
  State<AnimatedBusMarkerLayer> createState() => _AnimatedBusMarkerLayerState();
}

class _AnimatedBusMarkerLayerState extends State<AnimatedBusMarkerLayer>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  late List<BusMarkerPosition> _from;
  late List<BusMarkerPosition> _to;

  @override
  void initState() {
    super.initState();
    _from = List.of(widget.positions);
    _to = List.of(widget.positions);
    _controller = AnimationController(
      vsync: this,
      duration: widget.duration,
      value: 1,
    );
  }

  @override
  void didUpdateWidget(covariant AnimatedBusMarkerLayer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_sameTargets(_to, widget.positions)) {
      _to = List.of(widget.positions);
      return;
    }

    _from = _interpolate(
        _from, _to, Curves.easeInOutCubic.transform(_controller.value));
    _to = List.of(widget.positions);
    _controller
      ..duration = widget.duration
      ..forward(from: 0);
  }

  bool _sameTargets(
    List<BusMarkerPosition> first,
    List<BusMarkerPosition> second,
  ) {
    if (first.length != second.length) return false;
    final byId = {for (final position in first) position.id: position};
    for (final position in second) {
      final previous = byId[position.id];
      if (previous == null ||
          previous.point.latitude != position.point.latitude ||
          previous.point.longitude != position.point.longitude ||
          previous.bearing != position.bearing ||
          previous.color != position.color ||
          previous.tooltip != position.tooltip) {
        return false;
      }
    }
    return true;
  }

  List<BusMarkerPosition> _interpolate(
    List<BusMarkerPosition> from,
    List<BusMarkerPosition> to,
    double progress,
  ) {
    final previousById = {for (final position in from) position.id: position};
    return to.map((target) {
      final previous = previousById[target.id];
      if (previous == null) return target;

      final point = LatLng(
        _lerp(previous.point.latitude, target.point.latitude, progress),
        _lerp(previous.point.longitude, target.point.longitude, progress),
      );
      final movementBearing = _bearingBetween(previous.point, target.point);
      final startBearing = previous.bearing ?? movementBearing;
      final endBearing = target.bearing ?? movementBearing;

      return BusMarkerPosition(
        id: target.id,
        point: point,
        bearing: _lerpAngle(startBearing, endBearing, progress),
        tooltip: target.tooltip,
        color: target.color,
        onTap: target.onTap,
      );
    }).toList(growable: false);
  }

  double _lerp(double start, double end, double progress) =>
      start + (end - start) * progress;

  double _lerpAngle(double start, double end, double progress) {
    final difference = ((end - start + 540) % 360) - 180;
    return (start + difference * progress + 360) % 360;
  }

  double _bearingBetween(LatLng start, LatLng end) {
    final startLat = start.latitude * math.pi / 180;
    final endLat = end.latitude * math.pi / 180;
    final longitudeDelta = (end.longitude - start.longitude) * math.pi / 180;
    final y = math.sin(longitudeDelta) * math.cos(endLat);
    final x = math.cos(startLat) * math.sin(endLat) -
        math.sin(startLat) * math.cos(endLat) * math.cos(longitudeDelta);
    if (x == 0 && y == 0) return 0;
    return (math.atan2(y, x) * 180 / math.pi + 360) % 360;
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final progress = Curves.easeInOutCubic.transform(_controller.value);
        final positions = _interpolate(_from, _to, progress);
        return MarkerLayer(
          markers: positions.map((position) {
            return Marker(
              point: position.point,
              width: 54,
              height: 54,
              alignment: Alignment.center,
              child: GestureDetector(
                onTap: position.onTap,
                child: Tooltip(
                  message: position.tooltip,
                  child: BusMarkerVisual(
                    bearing: position.bearing ?? 0,
                    color: position.color,
                  ),
                ),
              ),
            );
          }).toList(growable: false),
        );
      },
    );
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }
}

class BusMarkerVisual extends StatelessWidget {
  final double bearing;
  final Color color;

  const BusMarkerVisual({
    super.key,
    required this.bearing,
    this.color = Colors.blue,
  });

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Transform.rotate(
        angle: bearing * math.pi / 180,
        child: Container(
          width: 42,
          height: 42,
          decoration: BoxDecoration(
            color: color,
            shape: BoxShape.circle,
            border: Border.all(color: Colors.white, width: 2),
            boxShadow: const [
              BoxShadow(
                color: Colors.black38,
                blurRadius: 7,
                offset: Offset(0, 2),
              ),
            ],
          ),
          child: const Icon(
            Icons.directions_bus_rounded,
            color: Colors.white,
            size: 27,
          ),
        ),
      ),
    );
  }
}
