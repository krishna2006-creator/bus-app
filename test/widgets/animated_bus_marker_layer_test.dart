import 'package:agni_college_bus_tracker/widgets/animated_bus_marker_layer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_map/flutter_map.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:latlong2/latlong.dart';

void main() {
  testWidgets('smoothly interpolates a bus between location updates',
      (tester) async {
    var positions = const [
      BusMarkerPosition(
        id: 'bus:1',
        point: LatLng(0, 0),
        tooltip: 'Bus 1',
      ),
    ];
    late StateSetter updatePositions;

    await tester.pumpWidget(
      MaterialApp(
        home: StatefulBuilder(
          builder: (context, setState) {
            updatePositions = setState;
            return Scaffold(
              body: FlutterMap(
                options: const MapOptions(
                  initialCenter: LatLng(0, 0),
                  initialZoom: 10,
                ),
                children: [
                  AnimatedBusMarkerLayer(positions: positions),
                ],
              ),
            );
          },
        ),
      ),
    );

    updatePositions(() {
      positions = const [
        BusMarkerPosition(
          id: 'bus:1',
          point: LatLng(2, 2),
          tooltip: 'Bus 1',
        ),
      ];
    });
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 600));

    var markerLayer = tester.widget<MarkerLayer>(find.byType(MarkerLayer));
    expect(markerLayer.markers.single.point.latitude, closeTo(1, 0.1));
    expect(markerLayer.markers.single.point.longitude, closeTo(1, 0.1));

    await tester.pump(const Duration(milliseconds: 600));
    markerLayer = tester.widget<MarkerLayer>(find.byType(MarkerLayer));
    expect(markerLayer.markers.single.point.latitude, closeTo(2, 0.01));
    expect(markerLayer.markers.single.point.longitude, closeTo(2, 0.01));
  });
}
