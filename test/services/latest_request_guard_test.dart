import 'package:agni_college_bus_tracker/services/latest_request_guard.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a newer request makes an earlier response stale', () {
    final guard = LatestRequestGuard();
    final olderRequest = guard.begin();
    final newerRequest = guard.begin();

    expect(guard.isCurrent(olderRequest), isFalse);
    expect(guard.isCurrent(newerRequest), isTrue);

    guard.invalidate();
    expect(guard.isCurrent(newerRequest), isFalse);
  });
}
