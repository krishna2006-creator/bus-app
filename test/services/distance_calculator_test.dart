import 'package:agni_college_bus_tracker/models/prediction_models.dart';
import 'package:agni_college_bus_tracker/services/distance_calculator.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:latlong2/latlong.dart' show LatLng;

void main() {
  test('OSRM GeoJSON is converted from longitude/latitude to LatLng', () {
    final route = DistanceCalculator.parseOsrmRouteResponse({
      'code': 'Ok',
      'routes': [
        {
          'distance': 12345,
          'duration': 65,
          'geometry': {
            'coordinates': [
              [80.2, 12.8],
              [80.3, 12.9],
            ],
          },
        },
      ],
    });

    expect(route, isNotNull);
    expect(route!.distanceKm, closeTo(12.345, 0.0001));
    expect(route.durationMinutes, 2);
    expect(route.points, const [LatLng(12.8, 80.2), LatLng(12.9, 80.3)]);
  });

  test('invalid or incomplete OSRM geometry is rejected', () {
    final route = DistanceCalculator.parseOsrmRouteResponse({
      'code': 'Ok',
      'routes': [
        {
          'distance': 1000,
          'duration': 60,
          'geometry': {
            'coordinates': [
              [80.2, 12.8],
              [181, 12.9],
            ],
          },
        },
      ],
    });

    expect(route, isNull);
  });

  test('a zero ETA is only valid for a bus already at the destination', () {
    PredictionResponse prediction(Map<String, dynamic> values) =>
        PredictionResponse.fromJson({
          'bus_id': 1,
          'bus_number': '1',
          'route_name': 'Route 1',
          'distance_km': 1.2,
          'eta_minutes': 0,
          ...values,
        });

    expect(prediction({}).hasTravelDuration, isFalse);
    expect(
      prediction({'distance_km': 0, 'eta_minutes': 0}).hasTravelDuration,
      isTrue,
    );
  });

  test('prediction retains student GPS origin metadata', () {
    final prediction = PredictionResponse.fromJson({
      'bus_id': 1,
      'bus_number': '1',
      'route_name': 'Route 1',
      'location_source': 'student',
      'origin_latitude': 12.8,
      'origin_longitude': 80.2,
      'speed_kmh': 18.5,
      'location_timestamp': '2026-12-31T10:00:00Z',
    });

    expect(prediction.locationSource, 'student');
    expect(prediction.originLatitude, 12.8);
    expect(prediction.originLongitude, 80.2);
    expect(prediction.speedKmh, 18.5);
    expect(
      prediction.originTimestamp,
      DateTime.parse('2026-12-31T10:00:00Z'),
    );
  });
}
